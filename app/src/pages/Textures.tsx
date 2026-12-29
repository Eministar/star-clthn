import { useEffect, useMemo, useState } from "react";
import { Dropdown, Option, SearchBox, Select, Spinner, tokens } from "@fluentui/react-components";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { Warning16Regular } from "@fluentui/react-icons";
import { api, errorMessage, formatBytes, TextureFilter, TextureRow, TextureSort } from "../api";
import { Key, useI18n } from "../i18n";
import { useApp } from "../state";
import { NoProject, PageTitle, TextureTabs } from "../components/common";
import { usePagedRows, VirtualList } from "../components/VirtualList";
import { showNativeMenu } from "../components/contextMenu";

const COLS = "minmax(92px, 2fr) minmax(72px, 1fr) 99px 77px 40px 83px 78px";
const SORTS: TextureSort[] = ["name", "resolutionDesc", "resolutionAsc", "memoryDesc", "memoryAsc", "fileSizeDesc", "fileSizeAsc"];
const PROBLEMS = ["oversized", "uncompressed", "nomips", "npot"] as const;

export function TexturesPage() {
  const { t } = useI18n();
  const app = useApp();
  const [search, setSearch] = useState("");
  const [q, setQ] = useState("");
  const [format, setFormat] = useState<string | undefined>();
  const [problem, setProblem] = useState<string | undefined>(app.pageParams.problem);
  const [sort, setSort] = useState<TextureSort>("name");
  const maxEdge = app.settings?.maxTextureSize ?? 2048;
  const [formats, setFormats] = useState<[string, number][]>([]);

  useEffect(() => {
    const h = setTimeout(() => setQ(search), 200);
    return () => clearTimeout(h);
  }, [search]);
  useEffect(() => {
    if (app.project) api.textureFormats().then(setFormats).catch(() => {});
  }, [app.project?.id, app.dataVersion]);

  const filter: TextureFilter = useMemo(
    () => ({ search: q || undefined, format, problem, sort, maxSize: maxEdge }),
    [q, format, problem, sort, maxEdge],
  );
  const rows = usePagedRows<TextureRow>((o, l) => api.listTextures(filter, o, l), [filter, app.dataVersion, app.project?.id]);

  if (!app.project)
    return (
      <div className="page">
        <PageTitle>{t("textures.title")}</PageTitle>
        <TextureTabs page="textures" />
        <NoProject />
      </div>
    );

  const isPot = (v: number) => v > 0 && (v & (v - 1)) === 0;
  const warn = { color: tokens.colorPaletteMarigoldForeground1 };

  const oversizedLabel = t("textures.overLimit", { n: maxEdge.toLocaleString() });
  const problemLabel = (value: string) => value === "oversized" ? oversizedLabel : t(`textures.problem.${value}` as Key);

  return (
    <div className="page fill">
      <PageTitle hint={t("textures.hint")}>{t("textures.title")}</PageTitle>
      <TextureTabs page="textures" />
      <div className="toolbar">
        <SearchBox placeholder={t("textures.searchPlaceholder")} value={search} onChange={(_, d) => setSearch(d.value)} style={{ width: 280 }} />
        <Dropdown
          value={format ?? `${t("textures.format")}: ${t("common.all")}`}
          selectedOptions={[format ?? ""]}
          onOptionSelect={(_, d) => setFormat(d.optionValue || undefined)}
          style={{ minWidth: 160 }}
          aria-label={t("textures.format")}
        >
          <Option value="">{t("common.all")}</Option>
          {formats.map(([f, n]) => (
            <Option key={f} value={f} text={f}>
              {f} ({n.toLocaleString()})
            </Option>
          ))}
        </Dropdown>
        <Dropdown
          value={problem ? problemLabel(problem) : t("textures.showAll")}
          selectedOptions={[problem ?? ""]}
          onOptionSelect={(_, d) => setProblem(d.optionValue || undefined)}
          style={{ minWidth: 170 }}
          aria-label={t("textures.problem")}
        >
          <Option value="">{t("textures.showAll")}</Option>
          {PROBLEMS.map((p) => (
            <Option key={p} value={p}>
              {problemLabel(p)}
            </Option>
          ))}
        </Dropdown>
        <Select aria-label={t("textures.sort")} value={sort} onChange={(e) => setSort(e.target.value as TextureSort)}>
          {SORTS.map((value) => <option key={value} value={value}>{t(`textures.sort.${value}`)}</option>)}
        </Select>
        <span className="muted" style={{ marginLeft: "auto", fontSize: 12 }}>
          {rows.total !== null && t("common.results", { n: rows.total.toLocaleString() })}
        </span>
      </div>
      <div className="list-header" style={{ gridTemplateColumns: COLS }}>
        <span>{t("textures.file")}</span>
        <span>{t("common.name")}</span>
        <span>{t("textures.size")}</span>
        <span>{t("textures.format")}</span>
        <span title={t("textures.mipsHint")}>{t("textures.mips")}</span>
        <span style={{ textAlign: "right" }} title={t("textures.memoryHint")}>{t("textures.memory")}</span>
        <span style={{ textAlign: "right" }} title={t("textures.fileSizeHint")}>{t("textures.fileSize")}</span>
      </div>
      {rows.error ? <div className="empty" role="alert">{errorMessage(rows.error)}</div> : rows.total === null ? (
        <div className="empty">
          <Spinner size="small" />
        </div>
      ) : rows.total === 0 ? (
        <div className="empty">{t("textures.empty")}</div>
      ) : (
        <VirtualList
          key={JSON.stringify([app.project.id, filter])}
          count={rows.total}
          get={rows.get}
          version={rows.version}
          render={(r) =>
            r ? (
              <div
                className="list-row"
                style={{ gridTemplateColumns: COLS }}
                role="button"
                tabIndex={0}
                title={t("textures.openFile")}
                onClick={() => app.navigate("studio", { path: r.absPath, returnItem: r.itemId ?? undefined })}
                onKeyDown={(e) => e.key === "Enter" && app.navigate("studio", { path: r.absPath, returnItem: r.itemId ?? undefined })}
                onContextMenu={(e) => {
                  e.preventDefault();
                  showNativeMenu([
                    {
                      text: t("validation.openItem"),
                      enabled: !!r.itemId,
                      action: () => r.itemId && app.navigate("clothing", { itemId: r.itemId }),
                    },
                    { text: t("common.showInExplorer"), action: () => revealItemInDir(r.absPath) },
                    { text: t("common.copyPath"), action: () => navigator.clipboard.writeText(r.absPath) },
                  ]);
                }}
              >
                <span className="truncate mono" title={r.fileName}>
                  {r.fileName}
                </span>
                <span className="truncate muted">{r.name}</span>
                <span className="texture-dimensions" style={!isPot(r.width) || !isPot(r.height) || Math.max(r.width, r.height) > maxEdge ? warn : undefined}>
                  {r.width}×{r.height}
                  {Math.max(r.width, r.height) > maxEdge && <span title={oversizedLabel} role="img" aria-label={oversizedLabel}><Warning16Regular /></span>}
                </span>
                <span style={r.compressed ? undefined : warn}>{r.format}</span>
                <span style={r.levels <= 1 && Math.max(r.width, r.height) > 4 ? warn : undefined}>{r.levels}</span>
                <span style={{ textAlign: "right" }} className="muted">
                  {r.dataSize !== null ? formatBytes(r.dataSize) : "–"}
                </span>
                <span style={{ textAlign: "right" }} className="muted">{formatBytes(r.fileSize)}</span>
              </div>
            ) : (
              <div className="list-row" style={{ gridTemplateColumns: COLS }}>
                <span className="tertiary">…</span>
              </div>
            )
          }
        />
      )}
    </div>
  );
}
