import { useState } from "react";
import {
  Button, Dialog, DialogActions, DialogBody, DialogContent, DialogSurface, DialogTitle, DialogTrigger, Spinner,
} from "@fluentui/react-components";
import { invoke } from "@tauri-apps/api/core";
import { open as openFile } from "@tauri-apps/plugin-dialog";
import { save } from "../api";
import { errorMessage } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";

type Entry = {
  code: string;
  index: number;
  status: "changed" | "left" | "right";
  fields: { name: string; left?: string; right?: string }[];
};
type Comparison = { leftFormat: string; rightFormat: string; identical: number; entries: Entry[] };

const NAMES: Record<string, [string, string]> = {
  aTexData: ["Texturen", "Textures"],
  texData: ["Texturen", "Textures"],
  propMask: ["Maske", "Mask"],
  ownsCloth: ["Stoffphysik", "Cloth physics"],
  dlcName: ["Collection", "Collection"],
  pedXml_expressionMods: ["Ausdruckswerte", "Expression values"],
  expressionMods: ["Ausdruckswerte", "Expression values"],
};

/** Compares two YMT files and converts between binary and XML. */
export function YmtCompare() {
  const app = useApp();
  const de = useI18n().lang === "de";
  const [paths, setPaths] = useState<[string, string]>(["", ""]);
  const [result, setResult] = useState<Comparison>();
  const [busy, setBusy] = useState(false);
  const formats = [result?.leftFormat, result?.rightFormat];
  const work = async (f: () => Promise<void>) => {
    setBusy(true);
    try {
      await f();
    } catch (e) {
      app.notify("error", errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  const choose = (i: number) => work(async () => {
    const path = await openFile({ filters: [{ name: "YMT", extensions: ["ymt", "xml"] }] });
    if (typeof path !== "string") return;
    const next: [string, string] = i ? [paths[0], path] : [path, paths[1]];
    setPaths(next);
    setResult(undefined);
    if (next[0] && next[1]) setResult(await invoke<Comparison>("ymt_compare", { left: next[0], right: next[1] }));
  });
  const convert = (i: number) => work(async () => {
    const xml = formats[i] === "binary";
    const base = paths[i].replace(/(\.ymt)?(\.xml)?$/i, "");
    const out = await save({
      defaultPath: base + (xml ? ".ymt.xml" : "_binary.ymt"),
      filters: [xml ? { name: "XML", extensions: ["xml"] } : { name: "YMT", extensions: ["ymt"] }],
    });
    if (!out) return;
    await invoke("ymt_convert", { path: paths[i], out });
    app.notify("success", de ? "YMT gespeichert" : "YMT saved", out);
  });
  const only = (side: "left" | "right") => (de ? "nur in " : "only in ") + (side === "left" ? "A" : "B");
  return (
    <Dialog>
      <DialogTrigger disableButtonEnhancement>
        <Button>{de ? "YMT vergleichen" : "Compare YMT"}</Button>
      </DialogTrigger>
      <DialogSurface style={{ maxWidth: 820 }}>
        <DialogBody>
          <DialogTitle>{de ? "YMT vergleichen" : "Compare YMT"}</DialogTitle>
          <DialogContent>
            {["A", "B"].map((name, i) => (
              <div key={name} style={{ display: "flex", gap: 8, alignItems: "center", marginBlock: 6 }}>
                <Button size="small" disabled={busy} onClick={() => void choose(i)}>
                  {name}: {de ? "Datei wählen…" : "Choose file…"}
                </Button>
                <span className="muted" style={{ flex: 1, minWidth: 0, overflowWrap: "anywhere" }}>{paths[i]}</span>
                {formats[i] && (
                  <Button size="small" disabled={busy} onClick={() => void convert(i)}>
                    {formats[i] === "xml" ? (de ? "Als binäre YMT…" : "As binary YMT…") : (de ? "Als XML…" : "As XML…")}
                  </Button>
                )}
              </div>
            ))}
            {busy && <Spinner size="small" />}
            {result && (
              <div data-testid="ymt-result" style={{ overflowWrap: "anywhere" }}>
                <strong>
                  {result.entries.length
                    ? `${de ? "Unterschiede" : "Differences"}: ${result.entries.length}`
                    : de ? "Inhalt identisch" : "Same content"}
                </strong>{" "}
                · {result.identical} {de ? "Einträge gleich" : "entries equal"}
                {result.entries.map((e) => (
                  <div key={`${e.code}/${e.index}`} style={{ marginTop: 10 }}>
                    <strong>{e.code ? `${e.code} ${String(e.index).padStart(3, "0")}` : de ? "Allgemein" : "General"}</strong>
                    {e.status !== "changed" && ` · ${only(e.status)}`}
                    {e.fields.map((f) => (
                      <div key={f.name}>
                        <span className="muted">{NAMES[f.name]?.[de ? 0 : 1] ?? f.name}: </span>
                        {f.left || "–"} → {f.right || "–"}
                      </div>
                    ))}
                  </div>
                ))}
              </div>
            )}
          </DialogContent>
          <DialogActions>
            <DialogTrigger disableButtonEnhancement>
              <Button>{de ? "Schließen" : "Close"}</Button>
            </DialogTrigger>
          </DialogActions>
        </DialogBody>
      </DialogSurface>
    </Dialog>
  );
}
