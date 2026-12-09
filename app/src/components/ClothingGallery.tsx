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
  return <div ref={ref} className="gallery-tile">
    <Button appearance={props.selected === item.id ? "primary" : "secondary"}
      className="gallery-open" aria-pressed={props.selected === item.id}
      onClick={() => props.select(item.id)} onDoubleClick={() => props.open(item.id)}
      onContextMenu={(e) => props.contextMenu(e, item.id)}
      onKeyDown={(e) => { if (e.key === "Enter") { e.preventDefault(); props.open(item.id); } }}
      title={result?.error ?? item.label ?? itemName(item)}>
      <span className="gallery-picture checkerboard">
        {result?.value ? <img src={result.value.url} alt={t(result.value.kind === "model" ? "preview.model" : "preview.texture")} /> : <ClothesHanger24Regular aria-hidden />}
      </span>
      <span className="gallery-label">
        <span className="truncate">{item.label || itemName(item)}</span>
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
    const observer = new ResizeObserver(([entry]) => setColumns(Math.max(1, Math.floor(entry.contentRect.width / 148))));
    observer.observe(element.current);
    return () => observer.disconnect();
  }, []);
  const virtual = useVirtualizer({
    count: Math.ceil(props.total / columns),
    getScrollElement: () => element.current,
    estimateSize: () => 168,
    overscan: 2,
  });
  return <div className="clothing-gallery" ref={element}>
    <div style={{ height: virtual.getTotalSize(), position: "relative" }}>
      {virtual.getVirtualItems().map((row) =>
        <div key={row.key} className="gallery-row" style={{ top: row.start, gridTemplateColumns: "repeat(" + columns + ", minmax(0, 1fr))" }}>
          {Array.from({ length: Math.min(columns, props.total - row.index * columns) }, (_, c) => {
            const item = props.get(row.index * columns + c);
            return item ? <Tile key={item.id} item={item} props={props} /> : <div key={"loading-" + c} className="gallery-tile" />;
          })}
        </div>)}
    </div>
  </div>;
}
