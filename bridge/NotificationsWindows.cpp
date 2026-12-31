/*
 * Copyright (c) 2026, the Lazybird developers.
 *
 * SPDX-License-Identifier: MIT
 */

#include <AK/AtomicRefCounted.h>
#include <AK/HashMap.h>
#include <AK/ScopeGuard.h>
#include <AK/StringBuilder.h>
#include <AK/Utf8View.h>
#include <LibCore/EventLoop.h>
#include <LibCore/File.h>
#include <LibCore/StandardPaths.h>
#include <LibFileSystem/FileSystem.h>
#include <LibGfx/ImageFormats/PNGWriter.h>

#include "Notifications.h"

// The headers of the toasts use this type without declaring it.
namespace ABI::Windows::UI {

struct Color;

}

#include <AK/Windows.h>
#include <roapi.h>
#include <windows.data.xml.dom.h>
#include <windows.ui.notifications.h>
#include <wrl/client.h>
#include <wrl/event.h>
#include <wrl/wrappers/corewrappers.h>

namespace Lazybird {

using Microsoft::WRL::Callback;
using Microsoft::WRL::ComPtr;
using Microsoft::WRL::Wrappers::HString;
using Microsoft::WRL::Wrappers::HStringReference;

namespace Foundation = ABI::Windows::Foundation;
namespace Toasts = ABI::Windows::UI::Notifications;
namespace Xml = ABI::Windows::Data::Xml::Dom;

using ActivatedHandler = Foundation::ITypedEventHandler<Toasts::ToastNotification*, IInspectable*>;
using DismissedHandler = Foundation::ITypedEventHandler<Toasts::ToastNotification*, Toasts::ToastDismissedEventArgs*>;
using FailedHandler = Foundation::ITypedEventHandler<Toasts::ToastNotification*, Toasts::ToastFailedEventArgs*>;

// The APP_ID of the shell.
static constexpr wchar_t application_id[] = L"com.lazybirdbrowser.Lazybird";
static constexpr wchar_t toast_group[] = L"pages";

static ErrorOr<void> result_of(HRESULT result)
{
    if (FAILED(result))
        return Error::from_windows_error(static_cast<u32>(result));
    return {};
}

static ErrorOr<HString> to_hstring(StringView text)
{
    auto wide = TRY(to_wide_string(text));
    HString string;
    TRY(result_of(string.Set(wide.data(), static_cast<unsigned>(wide.size() - 1))));
    return string;
}

static void append_xml_text(StringBuilder& builder, StringView text)
{
    for (auto code_point : Utf8View { text }) {
        switch (code_point) {
        case '&':
            builder.append("&amp;"sv);
            break;
        case '<':
            builder.append("&lt;"sv);
            break;
        case '>':
            builder.append("&gt;"sv);
            break;
        case '"':
            builder.append("&quot;"sv);
            break;
        default:
            // XML has no way to write the other control characters, or these two, and one would fail the whole toast.
            if ((code_point >= 0x20 || code_point == '\n' || code_point == '\t') && code_point != 0xfffe && code_point != 0xffff)
                builder.append_code_point(code_point);
        }
    }
}

static ByteString toast_xml(WebView::PlatformNotification const& notification, Optional<ByteString> const& icon_path)
{
    StringBuilder builder;
    builder.append("<toast><visual><binding template=\"ToastGeneric\"><text>"sv);
    append_xml_text(builder, notification.data.title.to_utf8());
    builder.append("</text><text>"sv);
    append_xml_text(builder, notification.data.body.to_utf8());
    builder.append("</text><text placement=\"attribution\">"sv);
    append_xml_text(builder, notification.attribution);
    builder.append("</text>"sv);
    if (icon_path.has_value()) {
        builder.append("<image placement=\"appLogoOverride\" src=\""sv);
        append_xml_text(builder, *icon_path);
        builder.append("\"/>"sv);
    }
    builder.append("</binding></visual>"sv);
    if (notification.data.silent.value_or(false))
        builder.append("<audio silent=\"true\"/>"sv);
    builder.append("</toast>"sv);
    return builder.to_byte_string();
}

// Windows shows toasts only for an application that it knows. An application without a Start menu shortcut, as this one
// may be, makes itself known with this key.
static ErrorOr<void> register_application()
{
    static constexpr wchar_t name[] = L"Lazybird";
    auto key = TRY(to_wide_string("Software\\Classes\\AppUserModelId\\com.lazybirdbrowser.Lazybird"sv));
    if (auto error = RegSetKeyValueW(HKEY_CURRENT_USER, key.data(), L"DisplayName", REG_SZ, name, sizeof(name)); error != ERROR_SUCCESS)
        return Error::from_windows_error(static_cast<u32>(error));
    return {};
}

class ToastNotificationBackend;

// Windows reports on threads of its own. Only the engine's thread touches `backend`.
struct ToastReports final : public AtomicRefCounted<ToastReports> {
    explicit ToastReports(ToastNotificationBackend* backend)
        : engine_event_loop(Core::EventLoop::current_weak())
        , backend(backend)
    {
    }

    void post(Function<void(ToastNotificationBackend&)> report)
    {
        engine_event_loop->deferred_invoke([self = NonnullRefPtr { *this }, report = move(report)] {
            if (self->backend)
                report(*self->backend);
        });
    }

    NonnullRefPtr<Core::WeakEventLoopReference> engine_event_loop;
    ToastNotificationBackend* backend { nullptr };
};

class ToastNotificationBackend final : public WebView::NotificationBackend {
public:
    ToastNotificationBackend()
        : m_reports(adopt_ref(*new ToastReports(this)))
    {
    }

    virtual ~ToastNotificationBackend() override
    {
        m_reports->backend = nullptr;
        // Without the browser, a click on a toast would do nothing. So none stay in the notification center.
        for (auto const& [id, toast] : m_toasts)
            take_down(toast);
    }

    virtual void show(WebView::PlatformNotification const& notification) override
    {
        // The new toast takes the tag of the old one, and so its place.
        Optional<Toast> replaced;
        if (notification.replaces.has_value())
            replaced = m_toasts.take(*notification.replaces);
        auto tag = replaced.has_value() ? replaced->tag : notification.id;

        auto toast = try_show(notification, tag);
        if (toast.is_error()) {
            warnln("Lazybird: Unable to show a notification: {}", toast.error());
            if (replaced.has_value())
                take_down(*replaced);
            if (on_failed)
                on_failed(notification.id);
            return;
        }
        if (replaced.has_value())
            remove_icon(*replaced);
        m_toasts.set(notification.id, toast.release_value());
        if (on_shown)
            on_shown(notification.id);
    }

    virtual void close(u64 id) override
    {
        auto toast = m_toasts.take(id);
        if (!toast.has_value())
            return;
        take_down(*toast);
        if (on_closed)
            on_closed(id, ByUser::No);
    }

private:
    struct Toast {
        ComPtr<Toasts::IToastNotification> notification;
        u64 tag { 0 };
        Optional<ByteString> icon_path;
    };

    ErrorOr<void> connect()
    {
        if (m_notifier)
            return {};
        TRY(register_application());

        ComPtr<Toasts::IToastNotificationManagerStatics> manager;
        TRY(result_of(RoGetActivationFactory(HStringReference(RuntimeClass_Windows_UI_Notifications_ToastNotificationManager).Get(), IID_PPV_ARGS(&manager))));
        ComPtr<Toasts::IToastNotificationManagerStatics2> manager_with_history;
        TRY(result_of(manager.As(&manager_with_history)));
        TRY(result_of(manager_with_history->get_History(&m_history)));
        TRY(result_of(manager->CreateToastNotifierWithId(HStringReference(application_id).Get(), &m_notifier)));
        return {};
    }

    ErrorOr<Toast> try_show(WebView::PlatformNotification const& notification, u64 tag)
    {
        TRY(connect());
        // Windows takes a toast without an error when the user turned toasts off. It can't tell before the first toast.
        Toasts::NotificationSetting setting;
        if (SUCCEEDED(m_notifier->get_Setting(&setting)) && setting != Toasts::NotificationSetting_Enabled)
            return Error::from_string_literal("The user turned notifications off in Windows");

        Toast toast { .notification = {}, .tag = tag, .icon_path = {} };
        if (notification.icon) {
            if (auto path = write_icon(*notification.icon, notification.id); !path.is_error())
                toast.icon_path = path.release_value();
        }
        ArmedScopeGuard remove_icon_on_failure = [&] { remove_icon(toast); };

        ComPtr<IInspectable> document;
        TRY(result_of(RoActivateInstance(HStringReference(RuntimeClass_Windows_Data_Xml_Dom_XmlDocument).Get(), &document)));
        ComPtr<Xml::IXmlDocumentIO> document_io;
        TRY(result_of(document.As(&document_io)));
        auto xml = TRY(to_hstring(toast_xml(notification, toast.icon_path)));
        TRY(result_of(document_io->LoadXml(xml.Get())));
        ComPtr<Xml::IXmlDocument> xml_document;
        TRY(result_of(document.As(&xml_document)));

        ComPtr<Toasts::IToastNotificationFactory> factory;
        TRY(result_of(RoGetActivationFactory(HStringReference(RuntimeClass_Windows_UI_Notifications_ToastNotification).Get(), IID_PPV_ARGS(&factory))));
        TRY(result_of(factory->CreateToastNotification(xml_document.Get(), &toast.notification)));

        ComPtr<Toasts::IToastNotification2> tagged;
        TRY(result_of(toast.notification.As(&tagged)));
        auto tag_string = TRY(to_hstring(ByteString::number(tag)));
        TRY(result_of(tagged->put_Tag(tag_string.Get())));
        TRY(result_of(tagged->put_Group(HStringReference(toast_group).Get())));
        // A page that replaces its notification has to ask for the user's attention again.
        if (notification.replaces.has_value() && !notification.data.renotify)
            TRY(result_of(tagged->put_SuppressPopup(true)));

        TRY(watch(*toast.notification.Get(), notification.id));
        TRY(result_of(m_notifier->Show(toast.notification.Get())));
        remove_icon_on_failure.disarm();
        return toast;
    }

    ErrorOr<void> watch(Toasts::IToastNotification& toast, u64 id)
    {
        EventRegistrationToken token {};
        auto on_activated = Callback<ActivatedHandler>([reports = m_reports, id](Toasts::IToastNotification*, IInspectable*) -> HRESULT {
            reports->post([id](auto& backend) { backend.did_click(id); });
            return S_OK;
        });
        TRY(result_of(toast.add_Activated(on_activated.Get(), &token)));

        auto on_dismissed = Callback<DismissedHandler>([reports = m_reports, id](Toasts::IToastNotification*, Toasts::IToastDismissedEventArgs* arguments) -> HRESULT {
            Toasts::ToastDismissalReason reason;
            // A toast that timed out is still in the notification center.
            if (SUCCEEDED(arguments->get_Reason(&reason)) && reason == Toasts::ToastDismissalReason_UserCanceled)
                reports->post([id](auto& backend) { backend.did_dismiss(id); });
            return S_OK;
        });
        TRY(result_of(toast.add_Dismissed(on_dismissed.Get(), &token)));

        auto on_toast_failed = Callback<FailedHandler>([reports = m_reports, id](Toasts::IToastNotification*, Toasts::IToastFailedEventArgs*) -> HRESULT {
            reports->post([id](auto& backend) { backend.did_fail(id); });
            return S_OK;
        });
        TRY(result_of(toast.add_Failed(on_toast_failed.Get(), &token)));
        return {};
    }

    void did_click(u64 id)
    {
        if (!m_toasts.contains(id))
            return;
        if (on_clicked)
            on_clicked(id);
        did_dismiss(id);
    }

    void did_dismiss(u64 id)
    {
        auto toast = m_toasts.take(id);
        if (!toast.has_value())
            return;
        remove_icon(*toast);
        if (on_closed)
            on_closed(id, ByUser::Yes);
    }

    void did_fail(u64 id)
    {
        auto toast = m_toasts.take(id);
        if (!toast.has_value())
            return;
        remove_icon(*toast);
        if (on_failed)
            on_failed(id);
    }

    void take_down(Toast const& toast)
    {
        // The first takes it off the screen, and the second out of the notification center.
        m_notifier->Hide(toast.notification.Get());
        if (auto tag = to_hstring(ByteString::number(toast.tag)); !tag.is_error())
            m_history->RemoveGroupedTagWithId(tag.value().Get(), HStringReference(toast_group).Get(), HStringReference(application_id).Get());
        remove_icon(toast);
    }

    // A toast shows only images from files.
    static ErrorOr<ByteString> write_icon(Gfx::Bitmap const& icon, u64 id)
    {
        auto png = TRY(Gfx::PNGWriter::encode(icon));
        auto path = ByteString::formatted("{}\\lazybird-notification-{}-{}.png", Core::StandardPaths::tempfile_directory(), GetCurrentProcessId(), id);
        auto file = TRY(Core::File::open(path, Core::File::OpenMode::Write));
        TRY(file->write_until_depleted(png));
        return path;
    }

    static void remove_icon(Toast const& toast)
    {
        if (toast.icon_path.has_value())
            (void)FileSystem::remove(*toast.icon_path, FileSystem::RecursionMode::Disallowed);
    }

    NonnullRefPtr<ToastReports> m_reports;
    ComPtr<Toasts::IToastNotifier> m_notifier;
    ComPtr<Toasts::IToastNotificationHistory> m_history;
    HashMap<u64, Toast> m_toasts;
};

NonnullOwnPtr<WebView::NotificationBackend> create_notification_backend()
{
    return make<ToastNotificationBackend>();
}

}
