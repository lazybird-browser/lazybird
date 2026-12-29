// Makes the Firefox add-ons site offer its extensions to Lazybird. The button that gets Firefox instead downloads the
// extension, which Lazybird installs once it is downloaded. The class names are those of
// https://github.com/mozilla/addons-frontend.
(() => {
    // The page that the script was meant for can be gone by the time it runs.
    if (location.origin !== "https://addons.mozilla.org") return;
    const installed = Symbol.for("lazybird.firefoxAddOnsSite");
    if (window[installed]) return;
    window[installed] = true;

    // The site's content security policy blocks a style element.
    const style = new CSSStyleSheet();
    style.replaceSync(".GetFirefoxBanner { display: none !important; }");
    document.adoptedStyleSheets = [...document.adoptedStyleSheets, style];

    const LABEL = "Add to Lazybird";
    const offerExtensions = () => {
        for (const button of document.querySelectorAll("a.GetFirefoxButton-button")) {
            // Lazybird can't use Firefox's themes, dictionaries and language packs.
            const addOn = button.closest(".Addon");
            if (addOn && !addOn.classList.contains("Addon-extension")) continue;
            const file = button
                .closest(".InstallButtonWrapper")
                ?.querySelector("a.InstallButtonWrapper-download-link");
            if (!file) continue;
            if (button.href !== file.href) button.href = file.href;
            // React keeps the text node and fails to update a page whose nodes were replaced.
            const text = button.firstChild;
            if (text && text.nodeValue !== LABEL) text.nodeValue = LABEL;
        }
    };

    // The site draws its next pages without loading them, and can draw a button again.
    const watch = () => {
        offerExtensions();
        new MutationObserver(offerExtensions).observe(document.documentElement, {
            subtree: true,
            childList: true,
            characterData: true,
            attributes: true,
            attributeFilter: ["href", "class"],
        });
    };
    // Until the page has loaded, React compares it with what the server sent, and draws it again when they differ.
    if (document.readyState === "complete") watch();
    else addEventListener("load", watch, { once: true });
})();
