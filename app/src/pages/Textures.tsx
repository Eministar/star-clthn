import { useEffect, useMemo, useState } from "react";
import { Dropdown, Option, SearchBox, Spinner, tokens } from "@fluentui/react-components";
import { revealItemInDir } from "@tauri-apps/plugin-opener";
import { api, formatBytes, TextureFilter, TextureRow } from "../api";
import { Key, useI18n } from "../i18n";
import { useApp } from "../state";
import { NoProject, PageTitle } from "../components/common";
import { usePagedRows, VirtualList } from "../components/VirtualList";
import { showNativeMenu } from "../components/contextMenu";

const COLS = "minmax(200px, 2fr) minmax(120px, 1fr) 110px 120px 50px 90px";
const PROBLEMS = ["oversized", "uncompressed", "nomips", "npot"] as const;

export function TexturesPage() {
  const { t } = useI18n();
  const app = useApp();
  const [search, setSearch] = useState("");
  const [q, setQ] = useState("");
  const [format, setFormat] = useState<string | undefined>();
  const [problem, setProblem] = useState<string | undefined>(app.pageParams.problem);
  const [formats, setFormats] = useState<[string, number][]>([]);

  useEffect(() => {
    const h = setTimeout(() => setQ(search), 200);
    return () => clearTimeout(h);
  }, [search]);
  useEffect(() => {
    if (app.project) api.textureFormats().then(setFormats).catch(() => {});
  }, [app.project?.id, app.dataVersion]);

  const filter: TextureFilter = useMemo(
    () => ({ search: q || undefined, format, problem, maxSize: app.settings?.maxTextureSize }),
    [q, format, problem, app.settings?.maxTextureSize],
  );
  const rows = usePagedRows<TextureRow>((o, l) => api.listTextures(filter, o, l), [filter, app.dataVersion, app.project?.id]);

  if (!app.project) return <div className="page"><NoProject /></div>;

  const isPot = (v: number) => v > 0 && (v & (v - 1)) === 0;
  const warn = { color: tokens.colorPaletteMarigoldForeground1 };

  return (
    <div className="page fill">
      <PageTitle>{t("textures.title")}</PageTitle>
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
          value={problem ? t(`textures.problem.${problem}` as Key) : `${t("textures.problem")}: ${t("common.none")}`}
          selectedOptions={[problem ?? ""]}
          onOptionSelect={(_, d) => setProblem(d.optionValue || undefined)}
          style={{ minWidth: 170 }}
          aria-label={t("textures.problem")}
        >
          <Option value="">{t("common.none")}</Option>
          {PROBLEMS.map((p) => (
            <Option key={p} value={p}>
              {t(`textures.problem.${p}` as Key)}
            </Option>
          ))}
        </Dropdown>
        <span className="muted" style={{ marginLeft: "auto", fontSize: 12 }}>
          {rows.total !== null && t("common.results", { n: rows.total.toLocaleString() })}
        </span>
      </div>
      <div className="list-header" style={{ gridTemplateColumns: COLS }}>
        <span>{t("textures.file")}</span>
        <span>{t("common.name")}</span>
        <span>{t("textures.size")}</span>
        <span>{t("textures.format")}</span>
        <span>{t("textures.mips")}</span>
        <span style={{ textAlign: "right" }}>{t("textures.memory")}</span>
      </div>
      {rows.total === null ? (
        <div className="empty">
          <Spinner size="small" />
        </div>
      ) : rows.total === 0 ? (
        <div className="empty">{t("textures.empty")}</div>
      ) : (
        <VirtualList
          count={rows.total}
          get={rows.get}
          version={rows.version}
          render={(r) =>
            r ? (
              <div
                className="list-row"
                style={{ gridTemplateColumns: COLS }}
                onDoubleClick={() => r.itemId && app.navigate("clothing", { itemId: r.itemId })}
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
                <span style={!isPot(r.width) || !isPot(r.height) || Math.max(r.width, r.height) > (app.settings?.maxTextureSize ?? 2048) ? warn : undefined}>
                  {r.width}×{r.height}
                </span>
                <span style={r.compressed ? undefined : warn}>{r.format}</span>
                <span style={r.levels <= 1 && Math.max(r.width, r.height) > 4 ? warn : undefined}>{r.levels}</span>
                <span style={{ textAlign: "right" }} className="muted">
                  {r.dataSize !== null ? formatBytes(r.dataSize) : "–"}
                </span>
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
