/*
 * Copyright (c) 2026-present, the Ladybird developers.
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: BSD-2-Clause
 */

#include <AK/AtomicRefCounted.h>
#include <AK/HashMap.h>
#include <AK/NonnullRefPtr.h>
#include <LibCore/EventLoop.h>
#include <LibWebView/StringConversionsMacOS.h>

#include "MainThreadMacOS.h"
#include "SpellChecking.h"

#import <AppKit/AppKit.h>

// Inline predictions are private AppKit API. Each selector is checked with "respondsToSelector:" before use, so if
// AppKit drops one, predictions stop showing and nothing else changes.
@interface NSSpellChecker (LazybirdInlinePredictions)
@property (class, readonly, getter=isAutomaticInlineCompletionEnabled) BOOL automaticInlineCompletionEnabled;
- (NSTextCheckingResult*)completionCandidateFromCandidates:(NSArray<NSTextCheckingResult*>*)candidates;
@end

namespace Lazybird {

using namespace WebView;

// The private text checking type that asks for a single completion of the word at the caret.
static constexpr NSTextCheckingTypes text_checking_type_single_completion = 1ULL << 29;

// Ladybird's spell checker for macOS asks AppKit on the thread that Ladybird runs on, which is the main thread in
// Ladybird's own app. Here AppKit's thread is not the engine's, so each request goes to the main thread, and each
// answer comes back to the engine's thread.

// The callbacks wait on the engine's thread, keyed by request. Only the key and the answer cross threads, so a
// callback, and what it holds of the engine, is never touched or destroyed on another thread.
template<typename Answer>
class PendingAnswers final : public AtomicRefCounted<PendingAnswers<Answer>> {
public:
    using Callback = Function<void(Answer)>;

    // Runs on the engine's thread.
    u64 add(Callback callback)
    {
        auto id = m_next_id++;
        m_callbacks.set(id, move(callback));
        return id;
    }

    // Runs on the engine's thread.
    void forget_all() { m_callbacks.clear(); }

    // Runs on any thread.
    void answer(u64 id, Answer answer)
    {
        m_engine_event_loop->deferred_invoke([pending = NonnullRefPtr { *this }, id, answer = move(answer)]() mutable {
            if (auto callback = pending->m_callbacks.take(id); callback.has_value())
                (*callback)(move(answer));
        });
    }

private:
    NonnullRefPtr<Core::WeakEventLoopReference> m_engine_event_loop { Core::EventLoop::current_weak() };
    HashMap<u64, Callback> m_callbacks;
    u64 m_next_id { 0 };
};

// AppKit's document tags come from AppKit, on the main thread. The engine's thread cannot wait for one, so it hands out
// tags of its own, and the main thread gets AppKit's tag for one the first time it's used.
struct DocumentTags final : public AtomicRefCounted<DocumentTags> {
    // Runs on the main thread.
    NSInteger appkit_tag(SpellChecker::DocumentTag tag)
    {
        return appkit_tags.ensure(tag, [] { return [NSSpellChecker uniqueSpellDocumentTag]; });
    }

    HashMap<SpellChecker::DocumentTag, NSInteger> appkit_tags;
};

class MacSpellChecker final : public SpellChecker {
public:
    virtual ~MacSpellChecker() override
    {
        m_checks->forget_all();
        m_guesses->forget_all();
        m_suggestions->forget_all();
        m_replacements->forget_all();
    }

    virtual DocumentTag create_document_tag() override
    {
        return m_next_document_tag++;
    }

    virtual void close_document_tag(DocumentTag tag) override
    {
        on_main_thread([tags = m_tags, tag] {
            if (auto appkit_tag = tags->appkit_tags.take(tag); appkit_tag.has_value())
                [[NSSpellChecker sharedSpellChecker] closeSpellDocumentWithTag:*appkit_tag];
        });
    }

    virtual void check(DocumentTag tag, Utf16String const& text, Function<void(Vector<Web::SpellingError>)> on_complete) override
    {
        auto id = m_checks->add(move(on_complete));
        NSString* string = utf16_string_to_ns_string(text);
        on_main_thread([tags = m_tags, checks = m_checks, tag, id, string] {
            auto handler = ^(NSInteger, NSArray<NSTextCheckingResult*>* results, NSOrthography*, NSInteger) {
                Vector<Web::SpellingError> errors;
                for (NSTextCheckingResult* result in results) {
                    if (result.resultType != NSTextCheckingTypeSpelling)
                        continue;
                    errors.append({ static_cast<u32>(result.range.location), static_cast<u32>(result.range.length) });
                }
                checks->answer(id, move(errors));
            };
            [[NSSpellChecker sharedSpellChecker] requestCheckingOfString:string
                                                                   range:NSMakeRange(0, string.length)
                                                                   types:NSTextCheckingTypeSpelling
                                                                 options:nil
                                                  inSpellDocumentWithTag:tags->appkit_tag(tag)
                                                       completionHandler:handler];
        });
    }

    virtual void guesses(DocumentTag tag, Utf16String const& word, Function<void(Vector<Utf16String>)> on_complete) override
    {
        auto id = m_guesses->add(move(on_complete));
        NSString* string = utf16_string_to_ns_string(word);
        on_main_thread([tags = m_tags, guesses = m_guesses, tag, id, string] {
            NSArray<NSString*>* appkit_guesses = [[NSSpellChecker sharedSpellChecker] guessesForWordRange:NSMakeRange(0, string.length)
                                                                                                 inString:string
                                                                                                 language:nil
                                                                                   inSpellDocumentWithTag:tags->appkit_tag(tag)];
            Vector<Utf16String> result;
            for (NSString* guess in appkit_guesses)
                result.append(ns_string_to_utf16_string(guess));
            guesses->answer(id, move(result));
        });
    }

    virtual void ignore(DocumentTag tag, Utf16String const& word) override
    {
        NSString* string = utf16_string_to_ns_string(word);
        on_main_thread([tags = m_tags, tag, string] {
            [[NSSpellChecker sharedSpellChecker] ignoreWord:string inSpellDocumentWithTag:tags->appkit_tag(tag)];
        });
    }

    // NB: The system dictionary learns the word for every app, so the tab's tag plays no part.
    virtual void learn(DocumentTag, Utf16String const& word) override
    {
        NSString* string = utf16_string_to_ns_string(word);
        on_main_thread([string] {
            [[NSSpellChecker sharedSpellChecker] learnWord:string];
        });
    }

    virtual bool can_suggest() const override
    {
        return [NSSpellChecker respondsToSelector:@selector(isAutomaticInlineCompletionEnabled)]
            && [NSSpellChecker instancesRespondToSelector:@selector(completionCandidateFromCandidates:)];
    }

    virtual void suggest(DocumentTag tag, Utf16String const& text, u32 caret_offset, Function<void(Optional<Web::WritingSuggestion>)> on_complete) override
    {
        if (!can_suggest()) {
            on_complete({});
            return;
        }

        auto id = m_suggestions->add(move(on_complete));
        NSString* string = utf16_string_to_ns_string(text);
        on_main_thread([tags = m_tags, suggestions = m_suggestions, tag, id, string, caret_offset] {
            // The user's "Show inline predictive text" setting, which can change at any time.
            if (!NSSpellChecker.isAutomaticInlineCompletionEnabled) {
                suggestions->answer(id, {});
                return;
            }
            auto handler = ^(NSInteger, NSArray<NSTextCheckingResult*>* candidates) {
                // The candidates arrive on an arbitrary queue, and the spell checker picks among them on the main
                // thread.
                on_main_thread([suggestions, id, candidates] {
                    Optional<Web::WritingSuggestion> suggestion;
                    NSTextCheckingResult* candidate = [[NSSpellChecker sharedSpellChecker] completionCandidateFromCandidates:candidates];
                    if (candidate && candidate.replacementString && candidate.range.location != NSNotFound) {
                        suggestion = Web::WritingSuggestion {
                            static_cast<u32>(candidate.range.location),
                            static_cast<u32>(candidate.range.length),
                            ns_string_to_utf16_string(candidate.replacementString),
                        };
                    }
                    suggestions->answer(id, move(suggestion));
                });
            };
            // The platform's own candidate types go along with the completion type, which is how the system asks.
            NSTextCheckingTypes types = NSTextCheckingTypeSpelling | NSTextCheckingTypeReplacement | NSTextCheckingTypeCorrection | text_checking_type_single_completion;
            [[NSSpellChecker sharedSpellChecker] requestCandidatesForSelectedRange:NSMakeRange(caret_offset, 0)
                                                                          inString:string
                                                                             types:types
                                                                           options:nil
                                                            inSpellDocumentWithTag:tags->appkit_tag(tag)
                                                                 completionHandler:handler];
        });
    }

    virtual void find_text_replacement(DocumentTag tag, Utf16String const& text, Function<void(Optional<Web::TextReplacement>)> on_complete) override
    {
        auto id = m_replacements->add(move(on_complete));
        NSString* string = utf16_string_to_ns_string(text);
        on_main_thread([tags = m_tags, replacements = m_replacements, tag, id, string] {
            // The user can turn text replacement off at any time.
            if (!NSSpellChecker.isAutomaticTextReplacementEnabled) {
                replacements->answer(id, {});
                return;
            }
            NSArray<NSTextCheckingResult*>* results = [[NSSpellChecker sharedSpellChecker] checkString:string
                                                                                                 range:NSMakeRange(0, string.length)
                                                                                                 types:NSTextCheckingTypeReplacement
                                                                                               options:nil
                                                                                inSpellDocumentWithTag:tags->appkit_tag(tag)
                                                                                           orthography:nil
                                                                                             wordCount:nil];
            // Only a replacement for the last word counts: That's the word the user just finished typing.
            Optional<Web::TextReplacement> replacement;
            for (NSTextCheckingResult* result in results) {
                if (result.resultType != NSTextCheckingTypeReplacement || NSMaxRange(result.range) != string.length || result.replacementString.length == 0)
                    continue;
                replacement = Web::TextReplacement {
                    static_cast<u32>(result.range.location),
                    static_cast<u32>(result.range.length),
                    ns_string_to_utf16_string(result.replacementString),
                };
            }
            replacements->answer(id, move(replacement));
        });
    }

private:
    DocumentTag m_next_document_tag { 1 };
    NonnullRefPtr<DocumentTags> m_tags { adopt_ref(*new DocumentTags) };
    NonnullRefPtr<PendingAnswers<Vector<Web::SpellingError>>> m_checks { adopt_ref(*new PendingAnswers<Vector<Web::SpellingError>>) };
    NonnullRefPtr<PendingAnswers<Vector<Utf16String>>> m_guesses { adopt_ref(*new PendingAnswers<Vector<Utf16String>>) };
    NonnullRefPtr<PendingAnswers<Optional<Web::WritingSuggestion>>> m_suggestions { adopt_ref(*new PendingAnswers<Optional<Web::WritingSuggestion>>) };
    NonnullRefPtr<PendingAnswers<Optional<Web::TextReplacement>>> m_replacements { adopt_ref(*new PendingAnswers<Optional<Web::TextReplacement>>) };
};

OwnPtr<WebView::SpellChecker> create_spell_checker()
{
    return make<MacSpellChecker>();
}

}
