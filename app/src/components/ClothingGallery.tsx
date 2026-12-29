import { Button } from "@fluentui/react-components";
import { ClothesHanger24Regular } from "@fluentui/react-icons";
import { useVirtualizer } from "@tanstack/react-virtual";
import { MouseEvent, useEffect, useLayoutEffect, useRef, useState } from "react";
import { api, ItemRow, itemName, ThumbnailMode } from "../api";
import { itemTitle, useI18n } from "../i18n";
import { useApp } from "../state";
import { useVisible } from "./ClothingPreview";
import { usePreviewRequest } from "./previewRequests";

interface GalleryProps {
  total: number;
  size: number;
  batch: number[];
  toggle: (id: number) => void;
  get: (index: number) => ItemRow | undefined;
  selected: number | null;
  select: (id: number) => void;
  open: (id: number) => void;
  contextMenu: (event: MouseEvent, id: number) => void;
  mode: ThumbnailMode;
}

function Tile({ item, props, index, remember }: { item: ItemRow; props: GalleryProps; index: number; remember: (index: number) => void }) {
  const { t } = useI18n();
  const app = useApp();
  const { ref, visible } = useVisible<HTMLDivElement>();
  const result = usePreviewRequest(visible ? JSON.stringify([app.project?.id, app.dataVersion, item.id, props.mode]) : null,
    () => api.clothingThumbnail(item.id, props.mode), true);
  const picked = props.batch.includes(item.id) || (!props.batch.length && props.selected === item.id);
  return <div ref={ref} className="gallery-tile" data-index={index}
    onClickCapture={e => { if (!e.ctrlKey) remember(index); }}
    onKeyDownCapture={e => { if (e.key === "Enter") remember(index); }}
    onContextMenuCapture={() => remember(index)}>
    <Button appearance={picked ? "primary" : "secondary"}
      className="gallery-open" aria-pressed={picked}
      onClick={e => e.ctrlKey ? props.toggle(item.id) : props.select(item.id)} onDoubleClick={() => props.open(item.id)}
      onContextMenu={(e) => props.contextMenu(e, item.id)}
      onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); props.open(item.id); } }}
      title={[result?.error, item.label || itemTitle(t, item), ...item.tags].filter(Boolean).join(" · ")}>
      <span className="gallery-picture checkerboard" style={{height: props.size - 37, position: "relative"}}>
        {item.issueCount > 0 && <span className="gallery-warning">⚠ {item.issueCount}</span>}
        {result?.value ? <img src={result.value.url} alt={result.value.kind === "custom" ? itemName(item) : t(result.value.kind === "model" ? "preview.model" : "preview.texture")} /> : <ClothesHanger24Regular aria-hidden />}
      </span>
      <span className="gallery-label">
        <span className="truncate">{item.favorite && "★ "}{item.label || itemTitle(t, item)}{item.tags.length > 0 && " · #" + item.tags.join(" #")}</span>
        <small className="truncate">{itemName(item)} · {t(item.textureCount === 1 ? "clothing.colour" : "clothing.colours", { n: item.textureCount })}</small>
      </span>
    </Button>
  </div>;
}

export function ClothingGallery(props: GalleryProps) {
  const element = useRef<HTMLDivElement>(null);
  const size = props.size;
  const [columns, setColumns] = useState(2);
  // A tile changes rows when the detail pane opens. Keep its visual offset,
  // even when the gallery is temporarily hidden by the wide preview.
  const anchor = useRef<{ index: number; offset: number } | null>(null);
  const remember = (index: number) => {
    const grid = element.current;
    if (grid) anchor.current = {
      index,
      offset: Math.floor(index / columns) * (size + 20) - grid.scrollTop,
    };
  };
  useEffect(() => {
    const grid = element.current;
    if (!grid) return;
    const observer = new ResizeObserver(() => {
      const width = grid.clientWidth;
      if (width > 0) setColumns(Math.max(1, Math.floor(width / size)));
    });
    observer.observe(grid);
    return () => observer.disconnect();
  }, [size]);
  const virtual = useVirtualizer({
    count: Math.ceil(props.total / columns),
    getScrollElement: () => element.current,
    estimateSize: () => props.size + 20,
    overscan: 2,
  });
  useLayoutEffect(() => virtual.measure(), [virtual, size, columns]);
  useLayoutEffect(() => {
    const grid = element.current;
    const saved = anchor.current;
    if (!grid || !saved || !grid.clientWidth) return;
    if (columns !== Math.max(1, Math.floor(grid.clientWidth / size))) return;
    grid.scrollTop = Math.floor(saved.index / columns) * (size + 20) - saved.offset;
    if (props.selected !== null) return;
    // A hidden virtual list remounts its visible rows after the resize event.
    const restoreFocus = () => {
      if (saved !== anchor.current) return true;
      const button = grid.querySelector<HTMLButtonElement>(`[data-index="${saved.index}"] .gallery-open`);
      if (!button) return false;
      button.focus({ preventScroll: true });
      anchor.current = null;
      return true;
    };
    if (restoreFocus()) return;
    const observer = new MutationObserver(() => {
      if (restoreFocus()) observer.disconnect();
    });
    observer.observe(grid, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [columns, size, props.selected]);

  return <div className="clothing-gallery" ref={element} tabIndex={-1}>
    <div style={{ height: virtual.getTotalSize(), position: "relative" }}>
      {virtual.getVirtualItems().map((row) =>
        <div key={row.key} className="gallery-row" style={{ top: row.start, height: row.size, gridTemplateColumns: "repeat(" + columns + ", minmax(0, 1fr))" }}>
          {Array.from({ length: Math.min(columns, props.total - row.index * columns) }, (_, c) => {
            const item = props.get(row.index * columns + c);
            return item ? <Tile key={item.id} item={item} props={props} index={row.index * columns + c} remember={remember} /> : <div key={"loading-" + c} className="gallery-tile" />;
          })}
        </div>)}
    </div>
  </div>;
}
