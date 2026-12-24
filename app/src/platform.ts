/** WKWebView on macOS reports "Macintosh"; WebView2 reports "Windows NT". */
export const isMac = /Macintosh/.test(navigator.userAgent);

/** Command on macOS, Ctrl elsewhere. */
export const isCommandKey = (e: { ctrlKey: boolean; metaKey: boolean }) => (isMac ? e.metaKey : e.ctrlKey);

// Element fullscreen is only unprefixed since Safari 16.4 (macOS 13.3).
type WebkitDocument = Document & { webkitFullscreenElement?: Element | null; webkitExitFullscreen?: () => void };
type WebkitElement = HTMLElement & { webkitRequestFullscreen?: () => void };

export const fullscreen = {
  events: ["fullscreenchange", "webkitfullscreenchange"],
  element: () => document.fullscreenElement ?? (document as WebkitDocument).webkitFullscreenElement ?? null,
  async enter(el: HTMLElement) {
    if (el.requestFullscreen) await el.requestFullscreen();
    else (el as WebkitElement).webkitRequestFullscreen?.();
  },
  async exit() {
    if (document.exitFullscreen) await document.exitFullscreen();
    else (document as WebkitDocument).webkitExitFullscreen?.();
  },
};
