import { Button, Dialog, DialogSurface, DialogBody, DialogContent, Input } from "@fluentui/react-components";
import { useEffect, useState } from "react";
import { api, errorMessage, itemName, ItemRow } from "../api";
import { Key, useI18n } from "../i18n";
import { PageId, useApp } from "../state";

export function Commands({ pages }: { pages: { id: PageId; key: Key }[] }) {
  const app = useApp(),
    { t, lang } = useI18n();
  const [open, setOpen] = useState(false),
    [q, setQ] = useState("");
  const [rows, setRows] = useState<ItemRow[]>([]);
  const key = "star:filters:" + app.project?.id;
  const [filters, setFilters] = useState<string[]>([]);
  const de = lang === "de";
  useEffect(() => {
    function keydown(e: KeyboardEvent) {
      if (e.ctrlKey && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setQ("");
        setOpen(true);
      }
    }
    window.addEventListener("keydown", keydown);
    return () => window.removeEventListener("keydown", keydown);
  }, []);
  useEffect(() => {
    try {
      setFilters(JSON.parse(localStorage.getItem(key) ?? "[]"));
    } catch {
      setFilters([]);
    }
  }, [key]);
  useEffect(() => {
    setRows([]);
    if (!open || !app.project || !q.trim()) return;
    let live = true;
    const timer = setTimeout(
      () =>
        api
          .listItems({ search: q }, 0, 12)
          .then((r) => {
            if (live) setRows(r.rows);
          })
          .catch((e) => {
            if (live) app.notify("error", errorMessage(e));
          }),
      180,
    );
    return () => {
      live = false;
      clearTimeout(timer);
    };
  }, [open, q, app.project?.id, app.dataVersion]);
  function go(id: PageId, params?: Record<string, unknown>) {
    setOpen(false);
    app.navigate(id, params);
  }
  const show = () => go("clothing", { search: q });
  return (
    <Dialog open={open} onOpenChange={(_, d) => setOpen(d.open)}>
      <DialogSurface aria-label="Ctrl + K">
        <DialogBody>
          <DialogContent className="stack">
            <Input
              autoFocus
              value={q}
              placeholder={de ? "Kleidung oder Funktion suchen" : "Find clothing or command"}
              onChange={(_, d) => setQ(d.value)}
              onKeyDown={(e) => {
                if (e.key === "Enter" && app.project && q.trim()) show();
              }}
            />
            <span className="muted">gender:male type:jbib resource:pack format:bc7 size:&gt;16MB tag:FIB favorite:true edited:7d resolution:&gt;2048</span>
            <div style={{ maxHeight: "55vh", overflowY: "auto", display: "grid" }}>
              {app.project && q.trim() && (
                <div>
                  <Button onClick={show}>{de ? "Alle Treffer" : "All matches"}</Button>
                  <Button
                    onClick={() => {
                      const next = filters.includes(q)
                        ? filters.filter((f) => f !== q)
                        : [q, ...filters].slice(0, 30);
                      setFilters(next);
                      localStorage.setItem(key, JSON.stringify(next));
                    }}
                  >
                    {filters.includes(q) ? "★" : "☆"} Filter
                  </Button>
                </div>
              )}
              {rows.map((r) => (
                <Button
                  key={r.id}
                  appearance="subtle"
                  onClick={() => go("clothing", { itemId: r.id, search: q })}
                >
                  {itemName(r)} {r.label} · {r.sourceName} · {r.collection}
                </Button>
              ))}
              {app.project &&
                !q &&
                filters.map((f) => (
                  <Button key={f} appearance="subtle" onClick={() => setQ(f)}>
                    ★ {f}
                  </Button>
                ))}
              {pages
                .filter((p) => t(p.key).toLowerCase().includes(q.toLowerCase()))
                .map((p) => (
                  <Button appearance="subtle" key={p.id} onClick={() => go(p.id)}>
                    {t(p.key)}
                  </Button>
                ))}
              {app.project && !q && (
                <Button
                  onClick={() => {
                    go("validation");
                    void api.startValidation().catch((e) => app.notify("error", errorMessage(e)));
                  }}
                >
                  {de ? "Analyse starten" : "Run validation"}
                </Button>
              )}
            </div>
          </DialogContent>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}
