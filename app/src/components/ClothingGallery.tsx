import { Button } from "@fluentui/react-components";
import { ClothesHanger24Regular } from "@fluentui/react-icons";
import { useVirtualizer } from "@tanstack/react-virtual";
import { MouseEvent, useEffect, useRef, useState } from "react";
import { api, ItemRow, itemName, ThumbnailMode } from "../api";
import { useI18n } from "../i18n";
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

function Tile({ item, props }: { item: ItemRow; props: GalleryProps }) {
  const { t } = useI18n();
  const app = useApp();
  const { ref, visible } = useVisible<HTMLDivElement>();
  const result = usePreviewRequest(visible ? JSON.stringify([app.project?.id, app.dataVersion, item.id, props.mode]) : null,
    () => api.clothingThumbnail(item.id, props.mode), true);
  const picked = props.batch.includes(item.id) || (!props.batch.length && props.selected === item.id);
  return <div ref={ref} className="gallery-tile">
    <Button appearance={picked ? "primary" : "secondary"}
      className="gallery-open" aria-pressed={picked}
      onClick={e => e.ctrlKey ? props.toggle(item.id) : props.select(item.id)} onDoubleClick={() => props.open(item.id)}
      onContextMenu={(e) => props.contextMenu(e, item.id)}
      onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); props.open(item.id); } }}
      title={[result?.error, item.label || itemName(item), ...item.tags].filter(Boolean).join(" · ")}>
      <span className="gallery-picture checkerboard" style={{height: props.size - 37, position: "relative"}}>
        {item.issueCount > 0 && <span className="gallery-warning">⚠ {item.issueCount}</span>}
        {result?.value ? <img src={result.value.url} alt={result.value.kind === "custom" ? itemName(item) : t(result.value.kind === "model" ? "preview.model" : "preview.texture")} /> : <ClothesHanger24Regular aria-hidden />}
      </span>
      <span className="gallery-label">
        <span className="truncate">{item.favorite && "★ "}{item.label || itemName(item)}{item.tags.length > 0 && " · #" + item.tags.join(" #")}</span>
        <small>{itemName(item)} · {t("clothing.variantsShort")} {item.textureCount}</small>
      </span>
    </Button>
  </div>;
}

export function ClothingGallery(props: GalleryProps) {
  const element = useRef<HTMLDivElement>(null);
  const [columns, setColumns] = useState(2);
  useEffect(() => {
    if (!element.current) return;
    const observer = new ResizeObserver(([entry]) => setColumns(Math.max(1, Math.floor(entry.contentRect.width / props.size))));
    observer.observe(element.current);
    return () => observer.disconnect();
  }, [props.size]);
  const virtual = useVirtualizer({
    count: Math.ceil(props.total / columns),
    getScrollElement: () => element.current,
    estimateSize: () => props.size + 20,
    overscan: 2,
  });
  useEffect(() => virtual.measure(), [virtual, props.size, columns]);
  return <div className="clothing-gallery" ref={element}>
    <div style={{ height: virtual.getTotalSize(), position: "relative" }}>
      {virtual.getVirtualItems().map((row) =>
        <div key={row.key} className="gallery-row" style={{ top: row.start, height: row.size, gridTemplateColumns: "repeat(" + columns + ", minmax(0, 1fr))" }}>
          {Array.from({ length: Math.min(columns, props.total - row.index * columns) }, (_, c) => {
            const item = props.get(row.index * columns + c);
            return item ? <Tile key={item.id} item={item} props={props} /> : <div key={"loading-" + c} className="gallery-tile" />;
          })}
        </div>)}
    </div>
  </div>;
}
