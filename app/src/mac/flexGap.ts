/** `gap` in flex containers exists since Safari 14.1 (macOS 11.3). Older
 *  WebKit parses it but ignores it there, so spacing is applied as margins. */

function supportsFlexGap(): boolean {
  const probe = document.createElement("div");
  probe.style.cssText = "display:flex;flex-direction:column;row-gap:1px;position:absolute";
  probe.append(document.createElement("div"), document.createElement("div"));
  document.documentElement.append(probe);
  const ok = probe.scrollHeight === 1;
  probe.remove();
  return ok;
}

const px = (v: string) => parseFloat(v) || 0;
/** Margins set here, to restore the original before measuring again. */
const patched = new WeakMap<HTMLElement, { side: "marginLeft" | "marginTop"; before: string }>();

function restore(el: HTMLElement) {
  const p = patched.get(el);
  if (!p) return;
  el.style[p.side] = p.before;
  patched.delete(el);
}

function space(box: HTMLElement) {
  const children = Array.from(box.children).filter((c): c is HTMLElement => c instanceof HTMLElement);
  children.forEach(restore);
  const cs = getComputedStyle(box);
  if (cs.display !== "flex" && cs.display !== "inline-flex") return;
  const column = cs.flexDirection.startsWith("column");
  const gap = px(column ? cs.rowGap || cs.getPropertyValue("grid-row-gap") : cs.columnGap);
  if (!gap) return;
  let first = true;
  for (const child of children) {
    const style = getComputedStyle(child);
    if (style.display === "none" || style.position === "absolute" || style.position === "fixed") continue;
    if (!first) {
      const side = column ? "marginTop" : "marginLeft";
      patched.set(child, { side, before: child.style[side] });
      child.style[side] = px(style[side]) + gap + "px";
    }
    first = false;
  }
}

export function installFlexGap(force = false) {
  if (!force && supportsFlexGap()) return;
  const queue = new Set<HTMLElement>();
  let frame = 0;
  const flush = () => {
    frame = 0;
    const boxes = Array.from(queue);
    queue.clear();
    boxes.forEach((b) => b.isConnected && space(b));
  };
  const add = (box: Node, deep: boolean) => {
    if (!(box instanceof HTMLElement)) return;
    queue.add(box);
    if (deep) box.querySelectorAll<HTMLElement>("*").forEach((el) => queue.add(el));
    if (!frame) frame = requestAnimationFrame(flush);
  };
  new MutationObserver((records) => {
    for (const r of records) {
      if (r.type === "attributes") {
        add(r.target, false);
        continue;
      }
      if (r.addedNodes.length || r.removedNodes.length) add(r.target, false);
      r.addedNodes.forEach((n) => add(n, true));
    }
    // Only `class` is watched: the margins set above must not trigger again.
  }).observe(document.documentElement, { childList: true, subtree: true, attributes: true, attributeFilter: ["class"] });
  add(document.documentElement, true);
}
