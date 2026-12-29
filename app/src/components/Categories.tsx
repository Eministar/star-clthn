import { invoke } from "@tauri-apps/api/core";
import { Button } from "@fluentui/react-components";
import { api, errorMessage } from "../api";
import { slotName, useI18n } from "../i18n";
import { useApp } from "../state";
import { usePreviewRequest } from "./previewRequests";
import { Group, Path } from "./Resources";

/** All clothing types of the open pack with their number of items: the overview for large packs. */
export function Categories({ path, gender, slot, pick }: {
  path?: Path; gender?: string; slot?: string; pick: (slot?: string) => void;
}) {
  const app = useApp();
  const { t } = useI18n();
  const groups = usePreviewRequest(JSON.stringify([app.project?.id, app.dataVersion]), async () => {
    const sources = await api.listSources();
    return Promise.all(sources.map(async (s) => ({ id: s.id, rows: await invoke<Group[]>("resource_groups", { source: s.id }) })));
  });
  if (groups?.error) return <div role="alert">{errorMessage(groups.error)}</div>;
  const counts = new Map<string, number>();
  let total = 0;
  for (const { id, rows } of groups?.value ?? []) {
    if (path && path.source.id !== id) continue;
    for (const g of rows) {
      if (path?.collection !== undefined && path.collection !== g.collection || gender && gender !== g.gender) continue;
      counts.set(g.slotCode, (counts.get(g.slotCode) ?? 0) + g.items);
      total += g.items;
    }
  }
  if (slot && !counts.has(slot)) counts.set(slot, 0); // the active filter stays visible
  if (counts.size === 0) return null;
  const chip = (code: string | undefined, name: string, n: number) => <Button key={code ?? ""} size="small" shape="circular"
    appearance={slot === code ? "primary" : "secondary"} aria-pressed={slot === code} title={code} onClick={() => pick(code)}>
    {name}&nbsp;<span className="category-count">{n.toLocaleString()}</span>
  </Button>;
  return <div className="category-bar" role="group" aria-label={t("clothing.type")}>
    {chip(undefined, t("clothing.allParts"), total)}
    {[...counts].sort((a, b) => b[1] - a[1]).map(([code, n]) => chip(code, slotName(t, code), n))}
  </div>;
}
