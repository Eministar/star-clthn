import {
  Button,
  Checkbox,
  Dialog,
  DialogBody,
  DialogContent,
  DialogSurface,
  DialogTitle,
  Field,
  Input,
  Textarea,
  Badge,
} from "@fluentui/react-components";
import { useState, useEffect } from "react";
import { invoke } from "@tauri-apps/api/core";
import { errorMessage } from "../api";
import { useApp } from "../state";
import { useI18n } from "../i18n";

type Doc = { revision: string; favorite: boolean; description: string; notes: string; tags: string[] };
export function Organization({ ids }: { ids: number[] }) {
  const app = useApp(),
    { lang } = useI18n(),
    de = lang === "de";
  const [open, show] = useState(false),
    [busy, working] = useState(false);
  const [docs, load] = useState<Doc[]>([]);
  const [tags, set] = useState("");
  const many = ids.length > 1;
  const first = docs[0];
  const names = tags.split(/[,\s]+/).filter(Boolean);
  const report = (e: unknown) => app.notify("error", errorMessage(e));
  const signature = JSON.stringify(ids);
  useEffect(() => {
    let active = true;
    load([]);
    set("");
    if (!open) return;
    void (async () => {
      const result: Doc[] = [];
      for (const id of ids) {
        if (!active) return;
        result.push(await invoke<Doc>("get_annotation", { id }));
      }
      if (active) {
        load(result);
        if (!many) set(result[0].tags.join(", "));
      }
    })().catch(report);
    return () => {
      active = false;
    };
  }, [open, signature]);
  async function save(remove = false) {
    working(true);
    try {
      const changes = docs.map((d, i) => [
        ids[i],
        {
          ...d,
          tags: !many
            ? names
            : remove
              ? d.tags.filter((t) => !names.some((n) => n.toLowerCase() === t.toLowerCase()))
              : [...d.tags, ...names],
        },
      ]);
      await invoke("save_annotations", { changes, project: app.project!.id });
      show(false);
      app.bumpData();
    } catch (e) {
      report(e);
    } finally {
      working(false);
    }
  }
  return (
    <>
      <Button onClick={() => show(true)}>☆ Tags{many ? " (" + ids.length + ")" : ""}</Button>
      <Dialog
        open={open}
        onOpenChange={(_, d) => {
          if (!busy) show(d.open);
        }}
      >
        <DialogSurface>
          <DialogBody>
            <DialogTitle>
              {de ? "Organisation" : "Organization"} · {ids.length}
            </DialogTitle>
            <DialogContent>
              {first && (
                <div className="stack">
                  {!many && (
                    <>
                      <Checkbox
                        label={de ? "Favorit" : "Favorite"}
                        checked={first.favorite}
                        onChange={() => load([{ ...first, favorite: !first.favorite }])}
                      />
                      <Field label={de ? "Beschreibung" : "Description"}>
                        <Input
                          value={first.description}
                          onChange={(_, d) => load([{ ...first, description: d.value }])}
                        />
                      </Field>
                      <Field label={de ? "Notizen" : "Notes"}>
                        <Textarea
                          value={first.notes}
                          onChange={(_, d) => load([{ ...first, notes: d.value }])}
                        />
                      </Field>
                    </>
                  )}
                  <Field label="Tags">
                    <Input placeholder="FIB, Police" value={tags} onChange={(_, d) => set(d.value)} />
                  </Field>
                  <div>
                    {names.map((n, i) => (
                      <Badge
                        key={i}
                        style={{
                          margin: 2,
                          color: "white",
                          background:
                            "hsl(" +
                            Array.from(n).reduce((a, c) => (a * 31 + c.charCodeAt(0)) % 360, 0) +
                            " 60% 33%)",
                        }}
                      >
                        {n}
                      </Badge>
                    ))}
                  </div>
                  <Button
                    appearance="primary"
                    disabled={busy || (many && !names.length)}
                    onClick={() => save()}
                  >
                    {many ? (de ? "Tags hinzufügen" : "Add tags") : de ? "Speichern" : "Save"}
                  </Button>
                  {many && (
                    <Button disabled={busy || !names.length} onClick={() => save(true)}>
                      {de ? "Tags entfernen" : "Remove tags"}
                    </Button>
                  )}
                </div>
              )}
              <Button disabled={busy} onClick={() => show(false)}>
                {de ? "Abbrechen" : "Cancel"}
              </Button>
            </DialogContent>
          </DialogBody>
        </DialogSurface>
      </Dialog>
    </>
  );
}
