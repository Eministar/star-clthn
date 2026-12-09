import { useEffect, useMemo, useState } from "react";
import {
  Accordion,
  AccordionHeader,
  AccordionItem,
  AccordionPanel,
  Badge,
  Button,
  Dropdown,
  Field,
  Input,
  Option,
  SearchBox,
  Spinner,
  Switch,
  tokens,
  Tooltip,
} from "@fluentui/react-components";
import { Cube20Regular, Edit16Regular, FolderOpen20Regular, Image20Regular } from "@fluentui/react-icons";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, errorMessage, FileRow, formatBytes, IssueRow, ItemDetail, ItemFilter, ItemRow, itemName } from "../api";
import { issueHint, issueTitle, useI18n } from "../i18n";
import { useApp } from "../state";
import { NoProject, PageTitle, SeverityIcon } from "../components/common";
import { usePagedRows, VirtualList } from "../components/VirtualList";
import { showNativeMenu } from "../components/contextMenu";
import { VariantEditor } from "./Variants";

const COMPONENT_SLOTS = ["head", "berd", "hair", "uppr", "lowr", "hand", "feet", "teef", "accs", "task", "decl", "jbib"];
const PROP_SLOTS = ["p_head", "p_eyes", "p_ears", "p_mouth", "p_lhand", "p_rhand", "p_lwrist", "p_rwrist", "p_hip", "p_lfoot", "p_rfoot", "ph_lhand", "ph_rhand"];
const COLS = "24px 92px minmax(90px, 1.3fr) minmax(90px, 1fr) 72px 40px";
/** "mp_f_neroclothing_6" → "neroclothing_6" (the ped is shown separately). */
const shortCollection = (c: string | null) => (c ? c.replace(/^mp_[mf]_/i, "") : "–");

function useDebounced<T>(v: T, ms: number): T {
  const [d, setD] = useState(v);
  useEffect(() => {
    const h = setTimeout(() => setD(v), ms);
    return () => clearTimeout(h);
  }, [v, ms]);
  return d;
}

export function ClothingPage() {
  const { t } = useI18n();
  const app = useApp();
  const [search, setSearch] = useState("");
  const [gender, setGender] = useState<string | undefined>();
  const [kind, setKind] = useState<string | undefined>();
  const [slot, setSlot] = useState<string | undefined>();
  const [withIssues, setWithIssues] = useState(false);
  const [selected, setSelected] = useState<number | null>(app.pageParams.itemId ?? null);
  const q = useDebounced(search, 200);

  const filter: ItemFilter = useMemo(
    () => ({ search: q || undefined, gender, kind, slotCode: slot, withIssues }),
    [q, gender, kind, slot, withIssues],
  );
  const rows = usePagedRows<ItemRow>((o, l) => api.listItems(filter, o, l), [filter, app.dataVersion, app.project?.id]);

  if (!app.project) return <div className="page"><NoProject /></div>;

  const genderLabel = (g: string | null) => (g === "male" ? t("common.male") : g === "female" ? t("common.female") : t("common.unknown"));
  const slots = kind === "prop" ? PROP_SLOTS : kind === "component" ? COMPONENT_SLOTS : [...COMPONENT_SLOTS, ...PROP_SLOTS];

  return (
    <div className="page fill">
      <PageTitle>{t("clothing.title")}</PageTitle>
      <div className="toolbar">
        <SearchBox
          placeholder={t("clothing.searchPlaceholder")}
          value={search}
          onChange={(_, d) => setSearch(d.value)}
          style={{ width: 280 }}
        />
        <Dropdown
          placeholder={t("clothing.gender")}
          value={gender ? genderLabel(gender) : t("common.all")}
          selectedOptions={[gender ?? ""]}
          onOptionSelect={(_, d) => setGender(d.optionValue || undefined)}
          style={{ minWidth: 130 }}
          aria-label={t("clothing.gender")}
        >
          <Option value="">{t("common.all")}</Option>
          <Option value="male">{t("common.male")}</Option>
          <Option value="female">{t("common.female")}</Option>
          <Option value="unknown">{t("common.unknown")}</Option>
        </Dropdown>
        <Dropdown
          value={kind === "component" ? t("common.component") : kind === "prop" ? t("common.prop") : t("common.all")}
          selectedOptions={[kind ?? ""]}
          onOptionSelect={(_, d) => {
            setKind(d.optionValue || undefined);
            setSlot(undefined);
          }}
          style={{ minWidth: 130 }}
          aria-label={t("clothing.type")}
        >
          <Option value="">{t("common.all")}</Option>
          <Option value="component">{t("common.component")}</Option>
          <Option value="prop">{t("common.prop")}</Option>
        </Dropdown>
        <Dropdown
          value={slot ?? `${t("clothing.slot")}: ${t("common.all")}`}
          selectedOptions={[slot ?? ""]}
          onOptionSelect={(_, d) => setSlot(d.optionValue || undefined)}
          style={{ minWidth: 130 }}
          aria-label={t("clothing.slot")}
        >
          <Option value="">{t("common.all")}</Option>
          {slots.map((s) => (
            <Option key={s} value={s}>
              {s}
            </Option>
          ))}
        </Dropdown>
        <Switch label={t("clothing.onlyIssues")} checked={withIssues} onChange={(_, d) => setWithIssues(d.checked)} />
        <span className="muted" style={{ marginLeft: "auto", fontSize: 12 }}>
          {rows.total !== null && t("common.results", { n: rows.total.toLocaleString() })}
        </span>
      </div>

      <div className="split">
        <div className="master">
          <div className="list-header" style={{ gridTemplateColumns: COLS }}>
            <span />
            <span>{t("clothing.slot")}</span>
            <span>{t("clothing.label")}</span>
            <span>{t("clothing.collection")}</span>
            <span>{t("clothing.gender")}</span>
            <span style={{ textAlign: "right" }} title={t("clothing.textures")}>
              {t("clothing.variantsShort")}
            </span>
          </div>
          {rows.total === null ? (
            <div className="empty">
              <Spinner size="small" />
            </div>
          ) : rows.total === 0 ? (
            <div className="empty">{app.project.items === 0 ? t("clothing.emptyProject") : t("clothing.empty")}</div>
          ) : (
            <VirtualList
              count={rows.total}
              get={rows.get}
              version={rows.version}
              render={(r) =>
                r ? (
                  <div
                    className={"list-row" + (selected === r.id ? " selected" : "")}
                    style={{ gridTemplateColumns: COLS }}
                    onClick={() => setSelected(r.id)}
                    onContextMenu={async (e) => {
                      e.preventDefault();
                      setSelected(r.id);
                      const d = await api.getItem(r.id);
                      const first = d.drawables[0] ?? d.variations[0]?.file;
                      if (!first) return;
                      showNativeMenu([
                        { text: t("common.showInExplorer"), action: () => revealItemInDir(first.absPath) },
                        { text: t("common.copyPath"), action: () => navigator.clipboard.writeText(first.absPath) },
                      ]);
                    }}
                  >
                    <span style={{ display: "flex" }}>
                      {r.worstSeverity !== null ? (
                        <SeverityIcon severity={r.worstSeverity} />
                      ) : r.kind === "prop" ? (
                        <Image20Regular />
                      ) : (
                        <Cube20Regular />
                      )}
                    </span>
                    <span className="mono">{itemName(r)}</span>
                    <span className="truncate" title={r.label ?? undefined}>
                      {r.label ?? <span className="tertiary">–</span>}
                    </span>
                    <span className="truncate muted" title={r.collection ?? undefined}>
                      {shortCollection(r.collection)}
                    </span>
                    <span className="muted truncate">{genderLabel(r.gender)}</span>
                    <span style={{ textAlign: "right" }}>{r.textureCount}</span>
                  </div>
                ) : (
                  <div className="list-row" style={{ gridTemplateColumns: COLS }}>
                    <span />
                    <span className="tertiary">…</span>
                  </div>
                )
              }
            />
          )}
        </div>
        <div className="detail">
          {selected === null ? <div className="empty">{t("clothing.select")}</div> : <ItemPanel id={selected} />}
        </div>
      </div>
    </div>
  );
}

function ItemPanel({ id }: { id: number }) {
  const { t } = useI18n();
  const app = useApp();
  const [d, setD] = useState<ItemDetail | null>(null);
  const [label, setLabel] = useState("");
  const [variantsOpen, setVariantsOpen] = useState(false);

  useEffect(() => {
    let alive = true;
    api
      .getItem(id)
      .then((x) => {
        if (!alive) return;
        setD(x);
        setLabel(x.item.label ?? "");
      })
      .catch((e) => alive && app.notify("error", errorMessage(e)));
    return () => {
      alive = false;
    };
  }, [id, app.dataVersion]);

  if (!d) return <Spinner size="small" />;
  const i = d.item;
  const saveLabel = async () => {
    if ((i.label ?? "") === label.trim()) return;
    try {
      await api.setItemLabel(i.id, label.trim() || null);
      app.bumpData();
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  return (
    <div>
      <div style={{ display: "flex", alignItems: "baseline", gap: 12 }}>
        <h2 className="mono" style={{ fontSize: 20, margin: "0 0 4px", fontFamily: "inherit", fontWeight: 600 }}>
          {itemName(i)}
          {i.variant && <span className="muted">_{i.variant}</span>}
        </h2>
        <Badge appearance="tint" shape="rounded">
          {i.kind === "prop" ? t("common.prop") : t("common.component")}
        </Badge>
      </div>
      <div className="muted" style={{ fontSize: 12, marginBottom: 12 }}>
        {i.ped || t("common.unknown")}
        {i.collection && ` · ${i.collection}`} · {i.sourceName}
      </div>

      <Field label={t("clothing.label")} style={{ marginBottom: 16 }}>
        <Input
          value={label}
          placeholder={t("clothing.labelPlaceholder")}
          onChange={(_, v) => setLabel(v.value)}
          onBlur={saveLabel}
          onKeyDown={(e) => e.key === "Enter" && (e.target as HTMLInputElement).blur()}
        />
      </Field>

      <div className="section-title" style={{ marginTop: 0 }}>
        {t("clothing.issues")}
      </div>
      {d.issues.length === 0 ? (
        <div className="muted" style={{ fontSize: 13 }}>
          {t("clothing.noIssues")}
        </div>
      ) : (
        <IssueGroups d={d} />
      )}

      <div className="section-title">{t("clothing.model")}</div>
      {d.drawables.length === 0 && <div className="muted" style={{ fontSize: 13 }}>{t("clothing.noModel")}</div>}
      {d.drawables.map((f) => (
        <FileCard key={f.id} f={f} />
      ))}
      {d.physics.length > 0 && (
        <>
          <div className="section-title">{t("clothing.physics")}</div>
          {d.physics.map((f) => (
            <FileCard key={f.id} f={f} />
          ))}
        </>
      )}

      <div className="section-title section-row">
        <span>
          {t("clothing.textures")} ({d.variations.length})
        </span>
        <Tooltip content={i.collection ? t("variants.edit") : t("clothing.noCollection")} relationship="description">
          <Button
            size="small"
            appearance="subtle"
            icon={<Edit16Regular />}
            disabled={!i.collection}
            onClick={() => setVariantsOpen(true)}
          >
            {t("clothing.editVariants")}
          </Button>
        </Tooltip>
      </div>
      {d.variations.map((v) => {
        const tex = v.textures[0];
        return (
          <div key={v.file.id} className="card">
            <span className="letter-badge">
              {(v.file.textureLetter ?? "?").toUpperCase()}
            </span>
            <div className="card-text">
              <span className="truncate selectable">{v.file.fileName}</span>
              <span className="card-desc">
                {tex ? `${tex.width}×${tex.height} · ${tex.format} · ${tex.levels} Mips` : "–"}
                {v.file.race && ` · ${v.file.race}`} · {formatBytes(v.file.size)}
                {v.textures.length > 1 && ` · ${t("clothing.textureCount", { n: v.textures.length })}`}
              </span>
            </div>
            <FileMenuButton f={v.file} />
          </div>
        );
      })}
      {variantsOpen && <VariantEditor itemId={i.id} name={itemName(i)} open={variantsOpen} onClose={() => setVariantsOpen(false)} />}

      <Accordion collapsible style={{ marginTop: 16 }} className="tech-accordion">
        <AccordionItem value="adv">
          <AccordionHeader>{t("clothing.advanced")}</AccordionHeader>
          <AccordionPanel>
            {[...d.drawables, ...d.physics, ...d.variations.map((v) => v.file)].map((f) => (
              <div key={f.id} className="tech-block">
                <div className="tech-title selectable" title={f.absPath}>
                  {f.fileName}
                </div>
                <div className="kv selectable">
                  <span>{t("textures.file")}</span>
                  <span className="mono wrap">{f.relPath}</span>
                  <span>{t("clothing.version")}</span>
                  <span>{f.rscVersion ?? "–"}</span>
                  <span>{t("clothing.inStream")}</span>
                  <span>{f.inStream ? t("common.yes") : t("common.no")}</span>
                  <span>{t("clothing.canonical")}</span>
                  <span className="mono wrap">{f.canonicalName ?? "–"}</span>
                  <span>{t("clothing.hash")}</span>
                  <span className="mono" title={f.hash ?? undefined}>
                    {f.hash ? `${f.hash.slice(0, 16)}…` : "–"}
                  </span>
                </div>
              </div>
            ))}
          </AccordionPanel>
        </AccordionItem>
      </Accordion>
    </div>
  );
}

/** Issues of one item grouped by code: one card per problem type with the affected files. */
function IssueGroups({ d }: { d: ItemDetail }) {
  const { t, lang } = useI18n();
  const files = new Map<number, FileRow>();
  [...d.drawables, ...d.physics, ...d.variations.map((v) => v.file)].forEach((f) => files.set(f.id, f));
  const groups = new Map<string, IssueRow[]>();
  for (const x of d.issues) groups.set(x.code, [...(groups.get(x.code) ?? []), x]);
  const sorted = [...groups.values()].sort((a, b) => a[0].severity - b[0].severity);
  return (
    <>
      {sorted.map((g) => {
        const x = g[0];
        const names = g.flatMap((i) => (i.fileIds.length ? i.fileIds.map((id) => files.get(id)?.fileName ?? null) : [null]));
        const shown = [...new Set(names.filter((n): n is string => !!n))];
        return (
          <div key={x.code} className="card issue-card">
            <SeverityIcon severity={x.severity} />
            <div className="card-text" style={{ gap: 4 }}>
              <span className="issue-head">
                <b>{issueTitle(lang, x.code)}</b>
                {g.length > 1 && (
                  <Badge appearance="tint" shape="rounded" size="small">
                    {t("clothing.affected", { n: g.length })}
                  </Badge>
                )}
              </span>
              <span className="card-desc">{issueHint(lang, x.code, x.suggestion)}</span>
              {shown.length > 0 ? (
                <ul className="issue-files selectable">
                  {shown.map((n) => (
                    <li key={n} title={n}>
                      {n}
                    </li>
                  ))}
                </ul>
              ) : (
                <span className="card-desc selectable wrap">{x.message}</span>
              )}
            </div>
          </div>
        );
      })}
    </>
  );
}

function FileCard({ f }: { f: FileRow }) {
  return (
    <div className="card">
      <Cube20Regular />
      <div className="card-text">
        <span className="truncate selectable">{f.fileName}</span>
        <span className="card-desc">
          {formatBytes(f.size)}
          {f.parseError && <span style={{ color: tokens.colorPaletteRedForeground1 }}> · {f.parseError}</span>}
        </span>
      </div>
      <FileMenuButton f={f} />
    </div>
  );
}

function FileMenuButton({ f }: { f: FileRow }) {
  const { t } = useI18n();
  return (
    <Button
      appearance="subtle"
      icon={<FolderOpen20Regular />}
      title={t("common.showInExplorer")}
      aria-label={t("common.showInExplorer")}
      onClick={() => revealItemInDir(f.absPath)}
      onContextMenu={(e) => {
        e.preventDefault();
        showNativeMenu([
          { text: t("common.showInExplorer"), action: () => revealItemInDir(f.absPath) },
          { text: t("common.copyPath"), action: () => navigator.clipboard.writeText(f.absPath) },
        ]);
      }}
    />
  );
}
