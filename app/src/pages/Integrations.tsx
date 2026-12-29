import { useCallback, useEffect, useMemo, useState } from "react";
import {
  Badge,
  Button,
  Radio,
  RadioGroup,
  SearchBox,
  Spinner,
  SpinButton,
  Switch,
  Tab,
  TabList,
  Tooltip,
  tokens,
} from "@fluentui/react-components";
import {
  Add20Regular,
  CheckmarkCircle20Filled,
  Copy20Regular,
  Delete20Regular,
  DismissCircle20Filled,
  Folder20Regular,
  Globe24Regular,
  Key24Regular,
  Eye24Regular,
  PlugConnected24Regular,
  PlugDisconnected24Regular,
  ShieldLock24Regular,
  ArrowSync20Regular,
} from "@fluentui/react-icons";
import { ask, open } from "@tauri-apps/plugin-dialog";
import {
  api,
  errorMessage,
  McpAuditEntry,
  McpClientConfig,
  McpPermission,
  McpSettings,
  McpStatus,
  McpTestStep,
  McpTool,
} from "../api";
import { formatDate, Key, useI18n } from "../i18n";
import { useApp } from "../state";
import { Card, PageTitle } from "../components/common";

import { Inspector } from "../components/Inspector";
type TabId = "overview" | "setup" | "tools" | "log" | "inspector";

const LEVELS: McpPermission[] = ["read", "edit", "full"];

function levelColor(l: McpPermission): "success" | "warning" | "danger" {
  return l === "read" ? "success" : l === "edit" ? "warning" : "danger";
}

export function IntegrationsPage() {
  const { t } = useI18n();
  const app = useApp();
  const [tab, setTab] = useState<TabId>(app.pageParams.tab === "inspector" ? "inspector" : "overview");
  const [status, setStatus] = useState<McpStatus | null>(null);

  const refresh = useCallback(() => {
    api.mcpStatus().then(setStatus).catch(() => {});
  }, []);
  useEffect(() => {
    refresh();
    const iv = window.setInterval(refresh, 3000);
    return () => window.clearInterval(iv);
  }, [refresh, app.settings]);

  const s = app.settings;
  if (!s) return null;
  const mcp = s.mcp;
  const update = async (patch: Partial<McpSettings>) => {
    await app.setSettings({ ...s, mcp: { ...mcp, ...patch } });
    refresh();
  };

  return (
    <div className="page">
      <PageTitle
        actions={
          status && (
            <Badge
              appearance="tint"
              shape="rounded"
              color={status.running ? "success" : status.error ? "danger" : "informative"}
              icon={status.running ? <PlugConnected24Regular /> : <PlugDisconnected24Regular />}
            >
              {status.running ? t("mcp.running") : status.error ? t("mcp.error") : t("mcp.stopped")}
            </Badge>
          )
        }
      >
        {t("mcp.title")}
      </PageTitle>
      <p className="muted" style={{ marginTop: -8, maxWidth: 820 }}>
        {t("mcp.intro")}
      </p>
      <TabList selectedValue={tab} onTabSelect={(_, d) => setTab(d.value as TabId)} style={{ marginBottom: 16 }}>
        <Tab value="overview">{t("mcp.tab.overview")}</Tab>
        <Tab value="setup">{t("mcp.tab.setup")}</Tab>
        <Tab value="tools">{t("mcp.tab.tools")}</Tab>
        <Tab value="log">{t("mcp.tab.log")}</Tab>
        <Tab value="inspector">FiveM Inspector</Tab>
      </TabList>
      {tab === "overview" && <Overview mcp={mcp} status={status} update={update} refresh={refresh} />}
      {tab === "setup" && <Setup status={status} />}
      {tab === "tools" && <Tools />}
      {tab === "log" && <Log status={status} />}
      {tab === "inspector" && <Inspector />}
    </div>
  );
}

function copy(text: string, app: ReturnType<typeof useApp>, msg: string) {
  navigator.clipboard.writeText(text).then(
    () => app.notify("success", msg),
    (e) => app.notify("error", errorMessage(e)),
  );
}

function Overview({
  mcp,
  status,
  update,
  refresh,
}: {
  mcp: McpSettings;
  status: McpStatus | null;
  update: (p: Partial<McpSettings>) => Promise<void>;
  refresh: () => void;
}) {
  const { t, lang } = useI18n();
  const app = useApp();
  const [port, setPort] = useState(mcp.port);
  useEffect(() => setPort(mcp.port), [mcp.port]);

  const setPermission = async (p: McpPermission) => {
    if (p === "full") {
      const ok = await ask(t("mcp.perm.fullConfirm"), { title: t("mcp.perm.full"), kind: "warning" });
      if (!ok) return;
    }
    await update({ permission: p });
  };

  const setNetwork = async (on: boolean) => {
    if (on) {
      const ok = await ask(t("mcp.network.confirm"), { title: t("mcp.network"), kind: "warning" });
      if (!ok) return;
      if (!mcp.token) {
        try {
          await api.mcpGenerateToken();
        } catch (e) {
          app.notify("error", errorMessage(e));
          return;
        }
        const fresh = await api.getSettings();
        await app.setSettings({ ...fresh, mcp: { ...fresh.mcp, allowNetwork: true } });
        refresh();
        return;
      }
    }
    await update({ allowNetwork: on });
  };

  const newToken = async () => {
    if (mcp.token) {
      const ok = await ask(t("mcp.token.regenConfirm"), { title: t("mcp.token"), kind: "warning" });
      if (!ok) return;
    }
    try {
      const tok = await api.mcpGenerateToken();
      const fresh = await api.getSettings();
      await app.setSettings(fresh);
      copy(tok, app, t("mcp.token.copied"));
      refresh();
    } catch (e) {
      app.notify("error", errorMessage(e));
    }
  };

  const addFolder = async () => {
    const sel = await open({ directory: true, multiple: true });
    if (!sel) return;
    const add = (Array.isArray(sel) ? sel : [sel]).filter((f) => !mcp.allowedFolders.includes(f));
    if (add.length) await update({ allowedFolders: [...mcp.allowedFolders, ...add] });
  };

  return (
    <>
      <div className="section-title" style={{ marginTop: 0 }}>
        {t("mcp.server")}
      </div>
      <Card icon={<Eye24Regular />} title={t("mcp.live")} description={t("mcp.liveHint")}>
        <Switch checked={mcp.liveView} onChange={(_, d) => update({ liveView: d.checked })} aria-label={t("mcp.live")} />
      </Card>
      <Card icon={<PlugConnected24Regular />} title={t("mcp.http")} description={t("mcp.httpHint")}>
        <Switch checked={mcp.httpEnabled} onChange={(_, d) => update({ httpEnabled: d.checked })} aria-label={t("mcp.http")} />
      </Card>
      {status?.error && (
        <div className="card" style={{ color: tokens.colorPaletteRedForeground1 }}>
          <DismissCircle20Filled />
          <span className="selectable">{status.error}</span>
        </div>
      )}
      {status?.running && status.url && (
        <Card
          icon={<Globe24Regular />}
          title={<span className="mono selectable">{status.url}</span>}
          description={t("mcp.runningSince", {
            since: formatDate(lang, status.startedAt),
            n: status.requests,
          })}
        >
          <Button icon={<Copy20Regular />} onClick={() => copy(status.url!, app, t("mcp.copied"))}>
            {t("mcp.copyUrl")}
          </Button>
        </Card>
      )}
      <Card icon={<Globe24Regular />} title={t("mcp.port")} description={t("mcp.portHint")}>
        <SpinButton
          value={port}
          min={1024}
          max={65535}
          onChange={(_, d) => {
            const v = d.value ?? parseInt(d.displayValue ?? "", 10);
            if (Number.isFinite(v)) setPort(Math.max(1024, Math.min(65535, v as number)));
          }}
          onBlur={() => port !== mcp.port && update({ port })}
          style={{ width: 110 }}
          aria-label={t("mcp.port")}
        />
      </Card>
      <Card
        icon={<PlugConnected24Regular />}
        title={t("mcp.stdio")}
        description={
          <>
            {t("mcp.stdioHint")} <span className="mono selectable">{status?.exePath} --mcp-stdio</span>
          </>
        }
      />

      <div className="section-title">{t("mcp.security")}</div>
      <div className="card stack" style={{ alignItems: "stretch" }}>
        <div style={{ display: "flex", gap: 16, alignItems: "flex-start" }}>
          <ShieldLock24Regular style={{ flexShrink: 0 }} />
          <div className="card-text" style={{ flex: 1 }}>
            <span>{t("mcp.perm")}</span>
            <span className="card-desc">{t("mcp.permHint")}</span>
            <RadioGroup value={mcp.permission} onChange={(_, d) => setPermission(d.value as McpPermission)} style={{ marginTop: 8 }}>
              {LEVELS.map((l) => (
                <Radio
                  key={l}
                  value={l}
                  label={
                    <span style={{ display: "flex", flexDirection: "column" }}>
                      <span>
                        {t(`mcp.perm.${l}` as Key)}{" "}
                        {status && (
                          <span className="card-desc">· {t("mcp.perm.tools", { n: LEVELS.slice(0, LEVELS.indexOf(l) + 1).reduce((a, x) => a + (status.toolsByLevel[x] ?? 0), 0) })}</span>
                        )}
                      </span>
                      <span className="card-desc">{t(`mcp.perm.${l}Desc` as Key)}</span>
                    </span>
                  }
                />
              ))}
            </RadioGroup>
          </div>
        </div>
      </div>
      <Card icon={<Key24Regular />} title={t("mcp.requireToken")} description={t("mcp.requireTokenHint")}>
        <Switch
          checked={mcp.requireToken || mcp.allowNetwork}
          disabled={mcp.allowNetwork}
          onChange={async (_, d) => {
            if (d.checked && !mcp.token) {
              await newToken();
              const fresh = await api.getSettings();
              await app.setSettings({ ...fresh, mcp: { ...fresh.mcp, requireToken: true } });
              refresh();
            } else await update({ requireToken: d.checked });
          }}
          aria-label={t("mcp.requireToken")}
        />
      </Card>
      <Card icon={<Key24Regular />} title={t("mcp.token")} description={mcp.token ? t("mcp.token.set") : t("mcp.token.none")}>
        {mcp.token && (
          <Button icon={<Copy20Regular />} onClick={() => copy(mcp.token, app, t("mcp.token.copied"))}>
            {t("mcp.token.copy")}
          </Button>
        )}
        <Button onClick={newToken}>{mcp.token ? t("mcp.token.regen") : t("mcp.token.generate")}</Button>
      </Card>
      <Card icon={<Globe24Regular />} title={t("mcp.network")} description={t("mcp.networkHint")}>
        <Switch checked={mcp.allowNetwork} onChange={(_, d) => setNetwork(d.checked)} aria-label={t("mcp.network")} />
      </Card>

      <div className="section-title">{t("mcp.folders")}</div>
      <div className="card stack" style={{ alignItems: "stretch" }}>
        <span className="card-desc">{t("mcp.foldersHint")}</span>
        {mcp.allowedFolders.map((f) => (
          <div key={f} style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <Folder20Regular />
            <span className="mono selectable" style={{ flex: 1 }}>
              {f}
            </span>
            <Tooltip content={t("mcp.folders.remove")} relationship="label">
              <Button
                appearance="subtle"
                icon={<Delete20Regular />}
                onClick={() => update({ allowedFolders: mcp.allowedFolders.filter((x) => x !== f) })}
              />
            </Tooltip>
          </div>
        ))}
        <div>
          <Button icon={<Add20Regular />} onClick={addFolder}>
            {t("mcp.folders.add")}
          </Button>
        </div>
        {status && (
          <details>
            <summary className="card-desc" style={{ cursor: "pointer" }}>
              {t("mcp.folders.effective", { n: status.allowedRoots.length })}
            </summary>
            {status.allowedRoots.map((r) => (
              <div key={r} className="mono selectable card-desc">
                {r}
              </div>
            ))}
          </details>
        )}
      </div>

      <div className="section-title">{t("mcp.sessions")}</div>
      <Sessions status={status} refresh={refresh} />
      <div className="section-title">{t("mcp.test")}</div>
      <ConnectionTest status={status} />
    </>
  );
}

function Sessions({ status, refresh }: { status: McpStatus | null; refresh: () => void }) {
  const { t, lang } = useI18n();
  if (!status) return <Spinner size="tiny" />;
  if (status.sessions.length === 0)
    return (
      <div className="card">
        <span className="muted">{t("mcp.sessions.none")}</span>
      </div>
    );
  return (
    <div className="card stack" style={{ alignItems: "stretch" }}>
      {status.sessions.map((x) => (
        <div key={x.id} style={{ display: "flex", alignItems: "center", gap: 12 }}>
          <PlugConnected24Regular />
          <div className="card-text" style={{ flex: 1 }}>
            <span>
              {x.clientName ?? t("mcp.sessions.unknown")} {x.clientVersion && <span className="card-desc">{x.clientVersion}</span>}
            </span>
            <span className="card-desc">
              {x.transport.toUpperCase()} · {t("mcp.protocol")} {x.protocolVersion} · {t("mcp.sessions.calls", { n: x.calls })} ·{" "}
              {t("mcp.sessions.lastSeen", { at: formatDate(lang, x.lastSeen) })}
            </span>
          </div>
          {x.transport === "http" && (
            <Button
              onClick={async () => {
                await api.mcpCloseSession(x.id);
                refresh();
              }}
            >
              {t("mcp.sessions.close")}
            </Button>
          )}
        </div>
      ))}
    </div>
  );
}

function ConnectionTest({ status }: { status: McpStatus | null }) {
  const { t } = useI18n();
  const app = useApp();
  const [busy, setBusy] = useState<"http" | "stdio" | null>(null);
  const [steps, setSteps] = useState<McpTestStep[] | null>(null);
  const run = async (tr: "http" | "stdio") => {
    setBusy(tr);
    setSteps(null);
    try {
      setSteps(await api.mcpTest(tr));
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setBusy(null);
    }
  };
  return (
    <div className="card stack" style={{ alignItems: "stretch" }}>
      <span className="card-desc">{t("mcp.testHint")}</span>
      <div style={{ display: "flex", gap: 8 }}>
        <Button disabled={!!busy || !status?.running} onClick={() => run("http")} icon={busy === "http" ? <Spinner size="tiny" /> : undefined}>
          {t("mcp.test.http")}
        </Button>
        <Button disabled={!!busy} onClick={() => run("stdio")} icon={busy === "stdio" ? <Spinner size="tiny" /> : undefined}>
          {t("mcp.test.stdio")}
        </Button>
      </div>
      {steps && (
        <div style={{ display: "flex", flexDirection: "column", gap: 4 }}>
          {steps.map((st, i) => (
            <div key={i} style={{ display: "flex", gap: 8, alignItems: "flex-start" }}>
              {st.ok ? (
                <CheckmarkCircle20Filled style={{ color: tokens.colorPaletteGreenForeground1, flexShrink: 0 }} />
              ) : (
                <DismissCircle20Filled style={{ color: tokens.colorPaletteRedForeground1, flexShrink: 0 }} />
              )}
              <span style={{ minWidth: 240 }}>{st.name}</span>
              <span className="card-desc selectable" style={{ flex: 1, wordBreak: "break-word" }}>
                {st.detail} <span className="muted">({st.ms} ms)</span>
              </span>
            </div>
          ))}
          <b style={{ marginTop: 4 }}>{steps.every((x) => x.ok) ? t("mcp.test.ok") : t("mcp.test.failed")}</b>
        </div>
      )}
    </div>
  );
}

function Setup({ status }: { status: McpStatus | null }) {
  const { t } = useI18n();
  const app = useApp();
  const [configs, setConfigs] = useState<McpClientConfig[]>([]);
  const [client, setClient] = useState("claude-code");
  const [transport, setTransport] = useState<"stdio" | "http">("stdio");
  useEffect(() => {
    api.mcpClientConfigs().then(setConfigs).catch((e) => app.notify("error", errorMessage(e)));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [status?.url, status?.requireToken, app.settings?.mcp.port]);
  const clients = useMemo(() => {
    const seen = new Map<string, string>();
    configs.forEach((c) => seen.set(c.id, c.name));
    return [...seen.entries()];
  }, [configs]);
  const transports = configs.filter((c) => c.id === client).map((c) => c.transport);
  const tr = transports.includes(transport) ? transport : transports[0];
  const cfg = configs.find((c) => c.id === client && c.transport === tr);

  return (
    <>
      <div className="section-title" style={{ marginTop: 0 }}>
        1 · {t("mcp.setup.client")}
      </div>
      <div className="card" style={{ flexWrap: "wrap", gap: 8 }}>
        {clients.map(([id, name]) => (
          <Button key={id} appearance={client === id ? "primary" : "secondary"} onClick={() => setClient(id)}>
            {name}
          </Button>
        ))}
      </div>
      <div className="section-title">2 · {t("mcp.setup.transport")}</div>
      <div className="card stack" style={{ alignItems: "stretch" }}>
        <RadioGroup value={tr} onChange={(_, d) => setTransport(d.value as "stdio" | "http")}>
          <Radio value="stdio" disabled={!transports.includes("stdio")} label={<span>{t("mcp.setup.stdio")}<br /><span className="card-desc">{t("mcp.setup.stdioDesc")}</span></span>} />
          <Radio value="http" disabled={!transports.includes("http")} label={<span>{t("mcp.setup.http")}<br /><span className="card-desc">{t("mcp.setup.httpDesc")}</span></span>} />
        </RadioGroup>
        {tr === "http" && !status?.running && <span style={{ color: tokens.colorPaletteMarigoldForeground1 }}>{t("mcp.setup.httpOff")}</span>}
      </div>
      {cfg && (
        <>
          <div className="section-title">3 · {t("mcp.setup.config")}</div>
          <div className="card stack" style={{ alignItems: "stretch" }}>
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <span className="card-desc" style={{ flex: 1 }}>
                {cfg.target === "Terminal" ? t("mcp.setup.terminal") : t("mcp.setup.file", { file: cfg.target })}
              </span>
              <Button icon={<Copy20Regular />} appearance="primary" onClick={() => copy(cfg.snippet, app, t("mcp.copied"))}>
                {t("mcp.setup.copy")}
              </Button>
            </div>
            <pre className="mono selectable code-block">{cfg.snippet}</pre>
            <span className="card-desc">{cfg.note}</span>
            {cfg.snippet.includes("<TOKEN>") && <span style={{ color: tokens.colorPaletteMarigoldForeground1 }}>{t("mcp.setup.tokenHint")}</span>}
          </div>
          <div className="section-title">4 · {t("mcp.setup.verify")}</div>
          <div className="card stack" style={{ alignItems: "stretch" }}>
            <span className="card-desc">{t("mcp.setup.verifyHint")}</span>
          </div>
          <ConnectionTest status={status} />
        </>
      )}
    </>
  );
}

function Tools() {
  const { t } = useI18n();
  const [tools, setTools] = useState<McpTool[]>([]);
  const [q, setQ] = useState("");
  const app = useApp();
  useEffect(() => {
    api.mcpTools().then(setTools).catch(() => {});
  }, [app.settings?.mcp.permission]);
  const ql = q.toLowerCase();
  const shown = tools.filter((x) => !ql || x.name.includes(ql) || x.title.toLowerCase().includes(ql) || x.description.toLowerCase().includes(ql));
  return (
    <>
      <div style={{ display: "flex", gap: 12, alignItems: "center", marginBottom: 12 }}>
        <SearchBox value={q} onChange={(_, d) => setQ(d.value)} placeholder={t("mcp.tools.search")} style={{ width: 320 }} />
        <span className="muted">
          {t("mcp.tools.count", { n: tools.length, available: tools.filter((x) => x.available).length })}
        </span>
      </div>
      <div className="card stack" style={{ alignItems: "stretch", gap: 10 }}>
        {shown.map((x) => (
          <div key={x.name} style={{ display: "flex", gap: 12, alignItems: "flex-start", opacity: x.available ? 1 : 0.55 }}>
            <div className="card-text" style={{ flex: 1 }}>
              <span>
                <span className="mono">{x.name}</span> <span className="card-desc">· {x.title}</span>
              </span>
              <span className="card-desc">{x.description}</span>
            </div>
            <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
              {x.destructive && (
                <Badge appearance="outline" color="danger" shape="rounded">
                  {t("mcp.tools.destructive")}
                </Badge>
              )}
              <Badge appearance="tint" color={levelColor(x.level)} shape="rounded">
                {t(`mcp.perm.${x.level}` as Key)}
              </Badge>
            </div>
          </div>
        ))}
      </div>
    </>
  );
}

function Log({ status }: { status: McpStatus | null }) {
  const { t, lang } = useI18n();
  const [entries, setEntries] = useState<McpAuditEntry[]>([]);
  const [onlyErrors, setOnlyErrors] = useState(false);
  const [onlyWrites, setOnlyWrites] = useState(false);
  const load = useCallback(() => {
    api.mcpAudit(500).then(setEntries).catch(() => {});
  }, []);
  useEffect(() => {
    load();
    const iv = window.setInterval(load, 3000);
    return () => window.clearInterval(iv);
  }, [load]);
  const shown = entries.filter(
    (e) => (!onlyErrors || e.ok === false || e.event.endsWith("error")) && (!onlyWrites || (e.level && e.level !== "read")),
  );
  return (
    <>
      <div style={{ display: "flex", gap: 16, alignItems: "center", marginBottom: 12, flexWrap: "wrap" }}>
        <Switch label={t("mcp.log.errors")} checked={onlyErrors} onChange={(_, d) => setOnlyErrors(d.checked)} />
        <Switch label={t("mcp.log.writes")} checked={onlyWrites} onChange={(_, d) => setOnlyWrites(d.checked)} />
        <Button icon={<ArrowSync20Regular />} onClick={load}>
          {t("mcp.log.refresh")}
        </Button>
        {status && (
          <Button icon={<Folder20Regular />} onClick={() => api.openFolder(status.auditPath.replace(/[\\/][^\\/]+$/, ""))}>
            {t("mcp.log.open")}
          </Button>
        )}
      </div>
      {shown.length === 0 ? (
        <div className="card">
          <span className="muted">{t("mcp.log.empty")}</span>
        </div>
      ) : (
        <div className="card stack" style={{ alignItems: "stretch", gap: 6 }}>
          {shown.map((e, i) => (
            <div key={i} style={{ display: "flex", gap: 10, alignItems: "flex-start" }}>
              {e.event === "tool_call" ? (
                e.ok ? (
                  <CheckmarkCircle20Filled style={{ color: tokens.colorPaletteGreenForeground1, flexShrink: 0 }} />
                ) : (
                  <DismissCircle20Filled style={{ color: tokens.colorPaletteRedForeground1, flexShrink: 0 }} />
                )
              ) : (
                <PlugConnected24Regular style={{ fontSize: 20, flexShrink: 0 }} />
              )}
              <span className="card-desc" style={{ minWidth: 150 }}>
                {formatDate(lang, e.ts)}
              </span>
              <div className="card-text" style={{ flex: 1 }}>
                <span>
                  {e.event === "tool_call" ? <span className="mono">{e.tool}</span> : t(`mcp.log.ev.${e.event}` as Key)}{" "}
                  <span className="card-desc">
                    · {e.client ?? "–"} · {e.transport || "–"}
                    {e.ms != null && ` · ${e.ms} ms`}
                  </span>
                  {e.level && e.level !== "read" && (
                    <Badge appearance="tint" color={levelColor(e.level)} shape="rounded" size="small" style={{ marginLeft: 6 }}>
                      {t(`mcp.perm.${e.level}` as Key)}
                    </Badge>
                  )}
                </span>
                {e.error && <span className="selectable" style={{ color: tokens.colorPaletteRedForeground1 }}>{e.error}</span>}
                {e.detail && <span className="card-desc selectable">{e.detail}</span>}
                {e.args != null && JSON.stringify(e.args) !== "{}" && (
                  <span className="mono card-desc selectable" style={{ wordBreak: "break-all" }}>
                    {JSON.stringify(e.args)}
                  </span>
                )}
              </div>
            </div>
          ))}
        </div>
      )}
    </>
  );
}
