import { GameTestButton } from "./GameTest";
import { Button, Field, Slider, Spinner, Tab, TabList } from "@fluentui/react-components";
import { Edit16Regular, Open20Regular, TextAdd20Regular, FullScreenMaximize20Regular, ShoppingBagTag20Regular } from "@fluentui/react-icons";
import { lazy, ReactNode, Suspense, useEffect, useRef, useState } from "react";
import { api, errorMessage, ItemDetail, itemName, ThumbnailMode } from "../api";
import { itemTitle, useI18n } from "../i18n";
import { fullscreen, isMac } from "../platform";
import { useApp } from "../state";
import { usePreviewRequest } from "./previewRequests";
import TextureViewer from "./TextureViewer";

const ModelViewer = lazy(() => import("./ModelViewer"));

export function useVisible<T extends HTMLElement>() {
  const ref = useRef<T>(null);
  const [visible, setVisible] = useState(false);
  useEffect(() => {
    if (!ref.current) return;
    const observer = new IntersectionObserver(([entry]) => setVisible(entry.isIntersecting));
    observer.observe(ref.current);
    return () => observer.disconnect();
  }, []);
  return { ref, visible };
}

function VariantButton({ variation, itemId, mode, isSelected, onSelect }: {
  variation: ItemDetail["variations"][number]; itemId: number; mode: ThumbnailMode; isSelected: boolean; onSelect: () => void;
}) {
  const { t } = useI18n();
  const app = useApp();
  const { ref, visible } = useVisible<HTMLDivElement>();
  const { file, textures } = variation;
  const image = usePreviewRequest(
    (visible || isSelected) && textures.length ? JSON.stringify([app.project?.id, app.dataVersion, itemId, file.id, file.hash, mode]) : null,
    () => api.clothingThumbnail(itemId, mode, file.id), true,
  );
  return <div ref={ref}>
    <Button className="preview-variant" appearance={isSelected ? "primary" : "secondary"}
      onClick={onSelect} aria-pressed={isSelected} title={file.fileName}
      aria-label={t("preview.variant") + " " + file.fileName}>
      <span className="preview-variant-picture checkerboard">
        {image?.value && <img src={image.value.url} alt="" draggable={false} />}
      </span>
      <span>{(file.textureLetter ?? "?").toUpperCase()}{file.race ? " · " + file.race : ""}</span>
    </Button>
  </div>;
}

export function ClothingPreview({ detail, information, detached = false, focus = 0, editVariants, initialVariant }: {
  detail: ItemDetail;
  information?: ReactNode;
  detached?: boolean;
  focus?: number;
  editVariants?: () => void;
  initialVariant?: number;
}) {
  const { t } = useI18n();
  const app = useApp();
  const preferred = detail.drawables.length ? "model" : detail.variations.length ? "texture" : "info";
  const [tab, setTab] = useState(detached && initialVariant ? "texture" : preferred);
  const [variant, setVariant] = useState(initialVariant);
  const [expanded, setExpanded] = useState(false);
  const [height, setHeight] = useState<number>();
  const host = useRef<HTMLElement>(null);
  const active = detail.variations.find((v) => v.file.id === variant) ?? detail.variations[0];
  const shown = tab === "model" && !detail.drawables.length || tab === "texture" && !active ? preferred : tab;
  const thumbnails = detail.variations.length ? <div className="preview-variants" aria-label={t("preview.variant")}>
    {detail.variations.map((v) => <VariantButton key={v.file.id} variation={v} isSelected={active?.file.id === v.file.id}
      itemId={detail.item.id} mode={shown === "model" ? "auto" : "texture"} onSelect={() => setVariant(v.file.id)} />)}
  </div> : <div className="preview-meta muted">{t("preview.noVariants")}</div>;
  useEffect(() => {
    if (focus > 0) {
      setTab(preferred);
      host.current?.scrollIntoView({ block: "nearest" });
      host.current?.focus({ preventScroll: true });
    }
  }, [focus, preferred]);
  useEffect(() => {
    const sync = () => setExpanded(!!host.current && fullscreen.element() === host.current);
    fullscreen.events.forEach((e) => document.addEventListener(e, sync));
    return () => fullscreen.events.forEach((e) => document.removeEventListener(e, sync));
  }, []);
  const full = async () => {
    try {
      if (host.current && fullscreen.element() === host.current) await fullscreen.exit();
      else if (host.current) await fullscreen.enter(host.current);
    } catch (e) { app.notify("error", errorMessage(e)); }
  };
  return <section className={"clothing-preview" + (expanded ? " expanded" : "")} tabIndex={-1} ref={host} aria-label={t("preview.open")}
    style={height ? { "--preview-height": height + "px" } as React.CSSProperties : undefined}
    onKeyDown={(e) => {
      if (e.key === "Enter" && e.altKey && shown !== "info") {
        e.preventDefault();
        void full();
      }
    }}>
    <div className="preview-heading">
      <TabList aria-label={t("preview.open")} selectedValue={shown} onTabSelect={(_, d) => setTab(String(d.value))}>
        <Tab value="model" disabled={!detail.drawables.length}>{t("preview.model")}</Tab>
        <Tab value="texture" disabled={!active}>{t("preview.texture")}</Tab>
        <Tab value="info">{t("preview.info")}</Tab>
      </TabList>
      <div className="preview-actions">
        {shown !== "info" && <Button appearance="subtle" size="small" icon={<FullScreenMaximize20Regular />}
          aria-label={t(expanded ? "preview.exitFull" : "preview.full")} title={t(expanded ? "preview.exitFull" : "preview.full") + (isMac ? " (⌥↩)" : " (Alt+Enter)")}
          onClick={() => void full()} />}
        {!detached && detail.drawables.length > 0 && <Button appearance="subtle" size="small" icon={<ShoppingBagTag20Regular />}
          onClick={() => app.navigate("showroom", { itemId: detail.item.id })}>{t("nav.showroom")}</Button>}
        {!detached && <Button appearance="subtle" size="small" icon={<Open20Regular />}
          aria-label={t("preview.window")} title={t("preview.window")}
          onClick={() => void api.openClothingPreview(detail.item.id).catch((e) => app.notify("error", errorMessage(e)))} />}
      </div>
    </div>
    {!detached && (active || editVariants) && <div className="preview-edit-actions">
      {active && detail.drawables.length > 0 && <Button size="small" appearance="primary" icon={<TextAdd20Regular />}
        onClick={() => app.navigate("studio", {
          path: active.file.absPath, returnItem: detail.item.id, returnVariant: active.file.id, returnPage: app.page, design: true,
        })}>
        {t("preview.design")}
      </Button>}
      {active && <Button size="small" appearance="subtle" icon={<Open20Regular />}
        onClick={() => app.navigate("studio", {
          path: active.file.absPath, returnItem: detail.item.id, returnVariant: active.file.id, returnPage: app.page,
        })}>
        {t("nav.studio")}
      </Button>}
      {active && <GameTestButton size="small" picks={[{ itemId: detail.item.id, variantId: active.file.id }]} />}
      {editVariants && <Button size="small" appearance="subtle" icon={<Edit16Regular />} onClick={async () => {
        try {
          if (host.current && fullscreen.element() === host.current) await fullscreen.exit();
          editVariants();
        } catch (e) { app.notify("error", errorMessage(e)); }
      }}>
        {t("clothing.editVariants")}
      </Button>}
    </div>}
    {shown === "model" && <Suspense fallback={<div className="preview-wait"><Spinner label={t("preview.modelLoading")} /></div>}>
      <ModelViewer files={detail.drawables} variant={active?.file.id} name={itemName(detail.item)} thumbnails={thumbnails} popoverMount={expanded ? host.current : undefined} />
    </Suspense>}
    {shown === "texture" && active && <>
      <TextureViewer variations={detail.variations} active={active} />
      {thumbnails}
    </>}
    {shown === "info" && (information ?? <div className="kv">
      <span>{t("clothing.model")}</span><span>{detail.drawables.map((f) => f.fileName).join(", ") || "–"}</span>
      <span>{t("clothing.textures")}</span><span>{detail.variations.length}</span>
      <span>{t("clothing.collection")}</span><span>{detail.item.collection ?? "–"}</span>
      <span>{t("clothing.gender")}</span><span>{detail.item.gender ? t(detail.item.gender === "male" ? "common.male" : "common.female") : t("common.unknown")}</span>
    </div>)}
    {!expanded && !detached && shown !== "info" && <details className="preview-advanced preview-size">
      <summary>{t("preview.resize")}</summary>
      <Field label={t("preview.resize")}><Slider min={240} max={760} step={20} value={height ?? 300} onChange={(_, d) => setHeight(d.value)} /></Field>
    </details>}
  </section>;
}

export function DetachedClothingPreview({ projectId, itemId }: { projectId: string; itemId: number }) {
  const app = useApp();
  const { t } = useI18n();
  const match = app.project?.id === projectId;
  const detail = usePreviewRequest(match ? projectId + "/" + itemId + "/" + app.dataVersion : null, () => api.getItem(itemId));
  return <main className="detached-preview">
    {!match ? <div className="empty" role="status">{t("preview.noProject")}</div>
      : detail?.value ? <>
        <h1>{itemTitle(t, detail.value.item)} <span className="mono muted">{itemName(detail.value.item)}</span></h1>
        <ClothingPreview detail={detail.value} detached />
      </> : detail?.error ? <div role="alert">{detail.error}</div> : <Spinner label={t("preview.modelLoading")} />}
  </main>;
}
