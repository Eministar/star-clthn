import { Button, SearchBox, Select, Spinner } from "@fluentui/react-components";
import { ArrowReset20Regular, ArrowSync20Regular, Camera20Regular, Dismiss20Regular, Image20Regular } from "@fluentui/react-icons";
import { save } from "@tauri-apps/plugin-dialog";
import { ChangeEvent, useEffect, useMemo, useRef, useState } from "react";
import { api, errorMessage, ItemFilter, ItemRow } from "../api";
import { ClothingGallery } from "../components/ClothingGallery";
import { NoProject, PageTitle, ShowroomTabs } from "../components/common";
import { applyMaterials } from "../components/ModelViewer";
import { usePreviewRequest } from "../components/previewRequests";
import { createShowroom, Garment, PICTURE, RoomName, ROOMS, Showroom } from "../components/showroomScene";
import { usePagedRows } from "../components/VirtualList";
import { itemTitle, useI18n } from "../i18n";
import { useApp } from "../state";
import { useDebounced } from "./Clothing";

const MAX = 5;
const LOGO_KEY = "showroom.logo";
const ROOM_KEY = "showroom.room";

interface Slot {
  key: number;
  itemId: number;
  /** Position in the item's colour list; wraps around. */
  colour: number;
  back: boolean;
}

function drawImage(url: string) {
  return new Promise<HTMLCanvasElement>((resolve, reject) => {
    const image = new Image();
    image.onload = () => {
      // SVG files without a size report 0.
      const [w, h] = [image.naturalWidth || 1024, image.naturalHeight || 1024];
      const scale = Math.min(1, 1024 / Math.max(w, h));
      const canvas = document.createElement("canvas");
      canvas.width = Math.max(1, Math.round(w * scale));
      canvas.height = Math.max(1, Math.round(h * scale));
      canvas.getContext("2d")!.drawImage(image, 0, 0, canvas.width, canvas.height);
      resolve(canvas);
    };
    image.onerror = () => reject(new Error("image"));
    image.src = url;
  });
}

function drawName(name: string) {
  const canvas = document.createElement("canvas");
  const context = canvas.getContext("2d")!;
  const style = () => { context.font = "600 200px 'Segoe UI Variable Display', 'Segoe UI', sans-serif"; context.letterSpacing = "36px"; };
  style();
  canvas.width = Math.ceil(context.measureText(name.toUpperCase()).width) + 40;
  canvas.height = 280;
  style(); // resizing resets the context
  context.fillStyle = "#f3efe9";
  context.textBaseline = "middle";
  context.fillText(name.toUpperCase(), 38, 140);
  return canvas;
}

/** One garment: loads it, keeps it in the 3D room and shows its controls below the picture. */
function StageItem({ slot, index, count, room, change, remove }: {
  slot: Slot; index: number; count: number; room: Showroom | null; change: (part: Partial<Slot>) => void; remove: () => void;
}) {
  const app = useApp();
  const { t } = useI18n();
  const version = JSON.stringify([app.project?.id, app.dataVersion, slot.itemId]);
  const detail = usePreviewRequest(version, () => api.getItem(slot.itemId));
  const file = detail?.value?.drawables[0];
  const colours = detail?.value?.variations ?? [];
  const colour = colours.length ? slot.colour % colours.length : 0;
  const variant = colours[colour]?.file.id;
  const geometry = usePreviewRequest(file ? version + file.id : null, async () => {
    const [drawable] = await api.clothingModelInfo(file!.id);
    if (!drawable?.lods.length) throw new Error(t("showroom.noModel"));
    return api.clothingModelGeometry(file!.id, 0, drawable.lods[0]);
  });
  const maps = usePreviewRequest(file ? JSON.stringify([version, file.id, variant]) : null,
    () => api.clothingModelTextures(file!.id, 0, variant));
  const [garment, setGarment] = useState<Garment | null>(null);
  useEffect(() => {
    if (!room || !geometry?.value) return;
    const added = room.addGarment(geometry.value);
    setGarment(added);
    return () => { setGarment(null); room.removeGarment(added); };
  }, [room, geometry?.value]);
  useEffect(() => { if (garment) room?.place(garment, index, count, slot.back); }, [room, garment, index, count, slot.back]);
  const [mapError, setMapError] = useState(false);
  useEffect(() => {
    if (!room || !garment) return;
    setMapError(false);
    return applyMaterials({ group: garment.group, refresh: room.refresh }, maps?.value, true, true, true, () => setMapError(true));
  }, [room, garment, maps?.value]);
  const error = detail?.error ?? (detail?.value && !file ? t("showroom.noModel") : undefined) ?? geometry?.error
    ?? maps?.error ?? (mapError ? t("preview.loadError") : undefined);
  const title = detail?.value ? detail.value.item.label || itemTitle(t, detail.value.item) : "…";
  return <div className="showroom-slot" role="group" aria-label={title}>
    <div className="showroom-slot-title">
      <span className="truncate" title={title}>{title}</span>
      {!error && !maps && <Spinner size="extra-tiny" />}
      <Button size="small" appearance="subtle" icon={<Dismiss20Regular />} title={t("showroom.remove")} aria-label={t("showroom.remove")} onClick={remove} />
    </div>
    {error ? <small role="alert">{error}</small> : <div className="showroom-slot-title">
      {colours.length > 1 && <Select size="small" value={colour} aria-label={t("preview.variant")}
        onChange={(e) => change({ colour: Number(e.target.value) })}>
        {colours.map((v, i) => <option key={v.file.id} value={i}>{t("showroom.colour", { n: (v.file.textureLetter ?? String(i + 1)).toUpperCase() })}</option>)}
      </Select>}
      <Button size="small" icon={<ArrowSync20Regular />} aria-pressed={slot.back} onClick={() => change({ back: !slot.back })}>
        {t(slot.back ? "preview.back" : "preview.front")}
      </Button>
    </div>}
  </div>;
}

export default function ShowroomPage() {
  const app = useApp();
  const { t } = useI18n();
  const host = useRef<HTMLDivElement>(null);
  const logoInput = useRef<HTMLInputElement>(null);
  const nextKey = useRef(1);
  const [room, setRoom] = useState<Showroom | null>(null);
  const [roomName, setRoomName] = useState<RoomName>(() => {
    const saved = localStorage.getItem(ROOM_KEY);
    return saved && Object.hasOwn(ROOMS, saved) ? saved as RoomName : "store";
  });
  const [failure, setFailure] = useState("");
  const [saving, setSaving] = useState(false);
  const [logo, setLogo] = useState(() => localStorage.getItem(LOGO_KEY));
  const [slots, setSlots] = useState<Slot[]>(() => app.pageParams.itemId ? [{ key: 0, itemId: app.pageParams.itemId, colour: 0, back: false }] : []);
  const [search, setSearch] = useState("");
  const query = useDebounced(search, 200);
  const filter: ItemFilter = useMemo(() => ({ search: query || undefined }), [query]);
  const rows = usePagedRows<ItemRow>((o, l) => api.listItems(filter, o, l), [filter, app.dataVersion]);
  const name = app.project?.name ?? "";

  useEffect(() => {
    if (!host.current) return;
    let closed = false;
    let runtime: Showroom | undefined;
    setFailure("");
    createShowroom(host.current, () => setFailure(t("preview.gpuLost")), roomName).then((created) => {
      if (closed) return created.dispose();
      runtime = created;
      setRoom(created);
    }, () => { if (!closed) setFailure(t("preview.gpu")); });
    return () => { closed = true; setRoom(null); runtime?.dispose(); };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [roomName]);
  useEffect(() => { room?.canvas.setAttribute("aria-label", t("showroom.title")); }, [room, t]);
  useEffect(() => {
    if (!room) return;
    let active = true;
    (logo ? drawImage(logo) : Promise.resolve(drawName(name))).catch(() => drawName(name))
      .then((image) => { if (active) room.setLogo(image); });
    return () => { active = false; };
  }, [room, logo, name]);

  if (!app.project) return <div className="page"><NoProject /></div>;

  const add = (itemId: number) => {
    if (slots.length >= MAX) return app.notify("info", t("showroom.full", { n: MAX }));
    const colour = slots.filter((s) => s.itemId === itemId).length;
    setSlots([...slots, { key: nextKey.current++, itemId, colour, back: false }]);
  };
  const chooseLogo = async (e: ChangeEvent<HTMLInputElement>) => {
    const file = e.target.files?.[0];
    e.target.value = "";
    if (!file) return;
    try {
      // Read as data URL: the app's content policy allows no blob images.
      const source = await new Promise<string>((resolve, reject) => {
        const reader = new FileReader();
        reader.onload = () => resolve(String(reader.result));
        reader.onerror = () => reject(reader.error);
        reader.readAsDataURL(file);
      });
      const image = (await drawImage(source)).toDataURL("image/png");
      setLogo(image);
      localStorage.setItem(LOGO_KEY, image);
    } catch { app.notify("error", t("showroom.logoError")); }
  };
  const picture = async () => {
    setSaving(true);
    try {
      const path = await save({ defaultPath: name + " Showroom.png", filters: [{ name: "PNG", extensions: ["png"] }] });
      if (!path) return;
      const image = await room?.picture();
      if (!image) throw new Error(t("preview.loadError"));
      await api.savePreviewPng(path, Array.from(new Uint8Array(await image.arrayBuffer())));
      app.notify("success", t("showroom.saved"), path);
    } catch (e) { app.notify("error", errorMessage(e)); } finally { setSaving(false); }
  };

  return <div className="page fill">
    <PageTitle hint={t("showroom.hint")}>{t("showroom.title")}</PageTitle>
    <ShowroomTabs page="showroom" />
    <div className="showroom">
      <div className="showroom-main">
        <div className="showroom-stage" ref={host}>
          {(failure || !room) && <div className="preview-status" role="status">{failure || <Spinner size="small" label={t("showroom.loading")} />}</div>}
        </div>
        <div className="toolbar">
          <Button appearance="primary" icon={<Camera20Regular />} disabled={!room || !!failure || !slots.length || saving}
            title={PICTURE.width + " × " + PICTURE.height} onClick={() => void picture()}>
            {t(saving ? "showroom.saving" : "showroom.save")}
          </Button>
          <Select value={roomName} aria-label={t("showroom.room")} title={t("showroom.room")} disabled={saving} onChange={(e) => {
            setRoomName(e.target.value as RoomName);
            localStorage.setItem(ROOM_KEY, e.target.value);
          }}>
            {(Object.keys(ROOMS) as RoomName[]).map((key) => <option key={key} value={key}>{t(`showroom.room.${key}`)}</option>)}
          </Select>
          <Button icon={<Image20Regular />} onClick={() => logoInput.current?.click()}>{t("showroom.logo")}</Button>
          {logo && <Button appearance="subtle" onClick={() => { setLogo(null); localStorage.removeItem(LOGO_KEY); }}>{t("showroom.logoRemove")}</Button>}
          <Button appearance="subtle" icon={<ArrowReset20Regular />} disabled={!room} onClick={() => room?.resetView()}>{t("preview.reset")}</Button>
          <input ref={logoInput} type="file" accept="image/*" hidden onChange={(e) => void chooseLogo(e)} />
        </div>
        <div className="showroom-slots">
          {slots.map((slot, i) => <StageItem key={slot.key} slot={slot} index={i} count={slots.length} room={room}
            change={(part) => setSlots((all) => all.map((s) => s.key === slot.key ? { ...s, ...part } : s))}
            remove={() => setSlots((all) => all.filter((s) => s.key !== slot.key))} />)}
        </div>
      </div>
      <div className="showroom-pick">
        <strong>{t("showroom.pick")}</strong>
        <p className="muted">{t("showroom.pickHint", { n: MAX })}</p>
        <SearchBox placeholder={t("clothing.searchPlaceholder")} value={search} onChange={(_, d) => setSearch(d.value)} />
        {rows.total === 0 ? <div className="empty">{t("clothing.empty")}</div>
          : <ClothingGallery total={rows.total ?? 0} get={rows.get} selected={null} select={add} open={add} size={148} batch={[]} toggle={add}
            contextMenu={(e) => e.preventDefault()} mode="auto" />}
      </div>
    </div>
  </div>;
}
