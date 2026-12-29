import { Button } from "@fluentui/react-components";
import { useEffect, useLayoutEffect, useState } from "react";
import { Key, useI18n } from "../i18n";
import { PageId, useApp } from "../state";

const DONE = "tour.done";
export const tourPending = () => localStorage.getItem(DONE) === null;

/** `at`: the element to point to; without it (or if the page does not show it) the card is centred. */
const STEPS: { id: string; page: PageId; at?: string }[] = [
  { id: "welcome", page: "home" },
  { id: "open", page: "home", at: ".start-hero, .next-step" },
  { id: "categories", page: "clothing", at: ".category-bar" },
  { id: "search", page: "clothing", at: ".clothing-toolbar" },
  { id: "items", page: "clothing", at: ".master" },
  { id: "problems", page: "validation", at: '.nav-item[data-page="validation"]' },
  { id: "showroom", page: "showroom", at: '.nav-item[data-page="showroom"]' },
  { id: "builder", page: "builder", at: '.nav-item[data-page="builder"]' },
  { id: "again", page: "home", at: ".nav-tour" },
];
const CARD = { width: 380, height: 250, gap: 14 };

/** Guided introduction: walks through the real pages and points at the controls. */
export function Tour({ onClose }: { onClose: () => void }) {
  const app = useApp();
  const { t } = useI18n();
  const [index, setIndex] = useState(0);
  const [box, setBox] = useState<DOMRect | null>(null);
  const step = STEPS[index];
  const last = index === STEPS.length - 1;
  const close = () => { localStorage.setItem(DONE, "1"); onClose(); };

  useEffect(() => { app.navigate(step.page); }, [step.page, app.navigate]);
  useLayoutEffect(() => {
    // Pages load their content bit by bit, so follow the element instead of measuring once.
    const measure = () => {
      const next = step.at ? document.querySelector(step.at)?.getBoundingClientRect() ?? null : null;
      setBox((old) => old && next && old.x === next.x && old.y === next.y && old.width === next.width && old.height === next.height ? old : next);
    };
    setBox(null);
    const timer = window.setInterval(measure, 100);
    measure();
    return () => window.clearInterval(timer);
  }, [step.at]);
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (e.key === "Escape") close();
      else if (e.key === "ArrowRight" && !last) setIndex(index + 1);
      else if (e.key === "ArrowLeft" && index > 0) setIndex(index - 1);
    };
    window.addEventListener("keydown", key);
    return () => window.removeEventListener("keydown", key);
  });

  const clamp = (v: number, max: number) => Math.max(12, Math.min(v, max - 12));
  let card: React.CSSProperties = { left: "50%", top: "50%", transform: "translate(-50%, -50%)" };
  if (box) {
    const right = box.right + CARD.gap + CARD.width < innerWidth;
    const below = box.bottom + CARD.gap + CARD.height < innerHeight;
    card = right ? { left: box.right + CARD.gap, top: clamp(box.top, innerHeight - CARD.height) }
      : { left: clamp(box.left, innerWidth - CARD.width), ...(below ? { top: box.bottom + CARD.gap } : { bottom: clamp(innerHeight - box.bottom + CARD.gap, innerHeight - CARD.height) }) };
  }
  return <div className="tour" role="dialog" aria-modal="true" aria-labelledby="tour-title" aria-describedby="tour-text">
    <div className={"tour-spot" + (box ? "" : " none")} style={box ? { left: box.left - 4, top: box.top - 4, width: box.width + 8, height: box.height + 8 } : undefined} />
    <div className="tour-card" style={card}>
      <small className="muted">{t("tour.step", { n: index + 1, total: STEPS.length })}</small>
      <h2 id="tour-title">{t(`tour.${step.id}.title` as Key)}</h2>
      <p id="tour-text" aria-live="polite">{t(`tour.${step.id}.text` as Key)}</p>
      <div className="tour-actions">
        {!last && <Button appearance="subtle" onClick={close}>{t("tour.skip")}</Button>}
        <span style={{ flex: 1 }} />
        {index > 0 && <Button onClick={() => setIndex(index - 1)}>{t("tour.back")}</Button>}
        <Button key={index} autoFocus appearance="primary" onClick={() => (last ? close() : setIndex(index + 1))}>{t(last ? "tour.done" : "tour.next")}</Button>
      </div>
    </div>
  </div>;
}
