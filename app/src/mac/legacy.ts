// Bundled into macOS builds only (alias "#legacy" in vite.config.ts).
// The system WebKit is as old as the system: macOS 10.13 ships Safari 11.
// core-js and the polyfills below only act where a feature is missing.
import "core-js/stable";
import ResizeObserverPolyfill from "resize-observer-polyfill";
import { installFlexGap } from "./flexGap";

window.ResizeObserver ??= ResizeObserverPolyfill as unknown as typeof ResizeObserver;

// Safari < 14: MediaQueryList is no EventTarget and only knows addListener.
if (window.MediaQueryList && !("addEventListener" in MediaQueryList.prototype)) {
  const proto = MediaQueryList.prototype as any;
  proto.addEventListener = function (_type: string, listener: () => void) {
    this.addListener(listener);
  };
  proto.removeEventListener = function (_type: string, listener: () => void) {
    this.removeListener(listener);
  };
}

// Safari < 14.1
if (!Blob.prototype.arrayBuffer) {
  Blob.prototype.arrayBuffer = function () {
    return new Response(this).arrayBuffer() as Promise<ArrayBuffer>;
  };
}

// Safari < 14
if (!Element.prototype.replaceChildren) {
  Element.prototype.replaceChildren = function (...nodes) {
    while (this.lastChild) this.removeChild(this.lastChild);
    this.append(...nodes);
  };
}

installFlexGap();
