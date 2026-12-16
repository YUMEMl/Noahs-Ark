// Noah's Ark GitHub Pages: language switch, code tabs, latest-release links.
// No inline script or style anywhere, so the page CSP can stay script-src 'self'.
(function () {
  "use strict";

  var STORAGE_LANG = "noahs_ark_site_lang";
  var RELEASE_API = "https://api.github.com/repos/YUMEMl/Noahs-Ark/releases/latest";
  var ALLOWED_DL_PREFIX = "https://github.com/YUMEMl/Noahs-Ark/releases/";
  var TAG_PATTERN = /^v?\d+\.\d+\.\d+$/;

  var root = document.documentElement;

  function readSavedLang() {
    try {
      var saved = localStorage.getItem(STORAGE_LANG);
      if (saved === "ja" || saved === "en") return saved;
    } catch (_) {}
    return null;
  }

  function detectLang() {
    var saved = readSavedLang();
    if (saved) return saved;
    var langs = navigator.languages && navigator.languages.length ? navigator.languages : [navigator.language || ""];
    for (var i = 0; i < langs.length; i++) {
      var l = String(langs[i]).toLowerCase();
      if (l.indexOf("ja") === 0) return "ja";
      if (l.indexOf("en") === 0) return "en";
    }
    return "en";
  }

  function metaContent(name) {
    var el = document.querySelector('meta[name="' + name + '"]');
    return el ? el.getAttribute("content") : null;
  }

  function applyLang(lang, persist) {
    var next = lang === "ja" ? "ja" : "en";
    root.setAttribute("data-lang", next);
    root.setAttribute("lang", next);

    var title = metaContent("x-title-" + next);
    if (title) document.title = title;
    var desc = metaContent("x-description-" + next);
    var descEl = document.querySelector('meta[name="description"]');
    if (desc && descEl) descEl.setAttribute("content", desc);

    var toggles = document.querySelectorAll("[data-lang-toggle]");
    for (var i = 0; i < toggles.length; i++) {
      toggles[i].setAttribute(
        "aria-label",
        next === "ja" ? "Switch to English" : "日本語に切り替える"
      );
    }

    if (persist) {
      try {
        localStorage.setItem(STORAGE_LANG, next);
      } catch (_) {}
    }
  }

  // Loaded synchronously in <head>, so the language is set before the first paint (no flash).
  applyLang(detectLang(), false);

  // Colour theme: a saved choice wins, otherwise follow the OS and keep following it live.
  var STORAGE_THEME = "noahs_ark_site_color";
  var darkQuery = window.matchMedia ? window.matchMedia("(prefers-color-scheme: dark)") : null;

  function readSavedTheme() {
    try {
      var saved = localStorage.getItem(STORAGE_THEME);
      if (saved === "light" || saved === "dark") return saved;
    } catch (_) {}
    return null;
  }

  function systemTheme() {
    return darkQuery && darkQuery.matches ? "dark" : "light";
  }

  function applyTheme(theme) {
    var next = theme === "dark" ? "dark" : "light";
    root.setAttribute("data-theme", next);
    var toggles = document.querySelectorAll("[data-theme-toggle]");
    for (var i = 0; i < toggles.length; i++) {
      var ja = root.getAttribute("data-lang") === "ja";
      var label = next === "dark"
        ? (ja ? "ライトモードに切り替える" : "Switch to light mode")
        : (ja ? "ダークモードに切り替える" : "Switch to dark mode");
      toggles[i].setAttribute("aria-label", label);
      toggles[i].setAttribute("title", label);
    }
  }

  // Same reason as the language: set before the first paint so a dark page never flashes white.
  applyTheme(readSavedTheme() || systemTheme());

  function initThemeToggle() {
    applyTheme(root.getAttribute("data-theme"));
    var toggles = document.querySelectorAll("[data-theme-toggle]");
    for (var i = 0; i < toggles.length; i++) {
      toggles[i].addEventListener("click", function () {
        var next = root.getAttribute("data-theme") === "dark" ? "light" : "dark";
        applyTheme(next);
        try {
          // Choosing the OS's own theme clears the override, so the page follows the OS again.
          if (next === systemTheme()) localStorage.removeItem(STORAGE_THEME);
          else localStorage.setItem(STORAGE_THEME, next);
        } catch (_) {}
      });
    }
    if (darkQuery) {
      var onSystemChange = function () {
        if (!readSavedTheme()) applyTheme(systemTheme());
      };
      if (darkQuery.addEventListener) darkQuery.addEventListener("change", onSystemChange);
      else if (darkQuery.addListener) darkQuery.addListener(onSystemChange);
    }
  }

  function initLangToggle() {
    var toggles = document.querySelectorAll("[data-lang-toggle]");
    for (var i = 0; i < toggles.length; i++) {
      toggles[i].addEventListener("click", function () {
        applyLang(root.getAttribute("data-lang") === "ja" ? "en" : "ja", true);
        applyTheme(root.getAttribute("data-theme")); // relabel the theme button
      });
    }
  }

  function initCodeTabs() {
    var tabs = Array.prototype.slice.call(document.querySelectorAll('.code [role="tab"]'));
    if (!tabs.length) return;

    function select(tab, focus) {
      tabs.forEach(function (t) {
        var on = t === tab;
        t.setAttribute("aria-selected", on ? "true" : "false");
        t.setAttribute("tabindex", on ? "0" : "-1");
        var pane = document.getElementById(t.getAttribute("aria-controls"));
        if (pane) pane.hidden = !on;
      });
      if (focus) tab.focus();
    }

    tabs.forEach(function (tab, index) {
      tab.addEventListener("click", function () {
        select(tab, false);
      });
      tab.addEventListener("keydown", function (e) {
        var next = null;
        if (e.key === "ArrowRight") next = tabs[(index + 1) % tabs.length];
        else if (e.key === "ArrowLeft") next = tabs[(index - 1 + tabs.length) % tabs.length];
        else if (e.key === "Home") next = tabs[0];
        else if (e.key === "End") next = tabs[tabs.length - 1];
        if (next) {
          e.preventDefault();
          select(next, true);
        }
      });
    });

    var copyBtn = document.querySelector("[data-copy]");
    if (!copyBtn) return;
    copyBtn.addEventListener("click", function () {
      var pane = document.querySelector('.code [role="tabpanel"]:not([hidden])');
      if (!pane || !navigator.clipboard) return;
      navigator.clipboard.writeText(pane.textContent.trim()).then(function () {
        var spans = copyBtn.querySelectorAll("span");
        var previous = [];
        for (var i = 0; i < spans.length; i++) previous.push(spans[i].textContent);
        if (spans[0]) spans[0].textContent = "Copied";
        if (spans[1]) spans[1].textContent = "コピーしました";
        copyBtn.setAttribute("aria-live", "polite");
        setTimeout(function () {
          for (var j = 0; j < spans.length; j++) spans[j].textContent = previous[j];
        }, 1600);
      });
    });
  }

  function setHref(selector, url) {
    if (!url) return;
    var links = document.querySelectorAll(selector);
    for (var i = 0; i < links.length; i++) links[i].setAttribute("href", url);
  }

  // Fill in the latest version and direct asset links. Links keep pointing at
  // /releases/latest if the API is offline, rate-limited or returns anything unexpected.
  function hydrateRelease() {
    if (!window.fetch) return;
    fetch(RELEASE_API, { headers: { Accept: "application/vnd.github+json" }, credentials: "omit" })
      .then(function (res) {
        return res.ok ? res.json() : null;
      })
      .then(function (data) {
        if (!data || typeof data.tag_name !== "string") return;
        var tag = data.tag_name;
        if (!TAG_PATTERN.test(tag)) return;

        var tagEls = document.querySelectorAll("[data-release-tag]");
        for (var i = 0; i < tagEls.length; i++) tagEls[i].textContent = tag;

        if (!Array.isArray(data.assets)) return;
        var setupUrl = null;
        var portableUrl = null;
        var companionUrl = null;

        data.assets.forEach(function (asset) {
          if (!asset || typeof asset.name !== "string" || typeof asset.browser_download_url !== "string") return;
          var url = asset.browser_download_url;
          if (url.indexOf(ALLOWED_DL_PREFIX) !== 0) return;
          var lower = asset.name.toLowerCase();
          if (lower.indexOf("setup.exe") !== -1) setupUrl = url;
          else if (lower.indexOf("portable.zip") !== -1) portableUrl = url;
          else if (lower.indexOf("companion") !== -1 && lower.slice(-4) === ".zip") companionUrl = url;
        });

        setHref("[data-dl-setup]", setupUrl);
        setHref("[data-dl-portable]", portableUrl);
        setHref("[data-dl-companion]", companionUrl);
      })
      .catch(function () {});
  }

  function init() {
    initLangToggle();
    initThemeToggle();
    initCodeTabs();
    hydrateRelease();
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", init);
  } else {
    init();
  }
})();
