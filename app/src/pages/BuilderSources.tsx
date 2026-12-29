import { useMemo, useState } from "react";
import { Badge, Button, Checkbox, Dropdown, Input, Option, ToggleButton } from "@fluentui/react-components";
import { Search20Regular } from "@fluentui/react-icons";
import { formatBytes, Selection, SourceEntry } from "../api";
import { itemTitle, slotName, useI18n } from "../i18n";
import { VirtualList } from "../components/VirtualList";

const pad = (n: number) => String(n).padStart(3, "0");

/** Selected items: key -> chosen texture letters (all letters of the item = everything). */
export type SourceSelection = Map<string, string[]>;

export function importable(e: SourceEntry) {
  return !e.problem;
}

/** Default selection: every importable item with all textures; duplicates only if not skipped. */
export function defaultSelection(items: SourceEntry[], skipDuplicates: boolean): SourceSelection {
  const m: SourceSelection = new Map();
  for (const e of items) {
    if (importable(e) && !(skipDuplicates && e.duplicateOf)) m.set(e.key, e.textures.map((t) => t.letter));
  }
  return m;
}

export function toRequestSelection(items: SourceEntry[], sel: SourceSelection): Selection[] {
  const out: Selection[] = [];
  for (const e of items) {
    const letters = sel.get(e.key);
    if (!letters || letters.length === 0) continue;
    out.push({ key: e.key, letters: letters.length === e.textures.length ? [] : letters, collection: null });
  }
  return out;
}

export function SourceItems({
  items,
  selection,
  onChange,
  disabled,
  numbers,
  answer,
}: {
  items: SourceEntry[];
  selection: SourceSelection;
  onChange: (s: SourceSelection) => void;
  disabled: boolean;
  /** New number per item key, as soon as it is known. */
  numbers: Map<string, number>;
  answer: (items: SourceEntry[], gender: "male" | "female") => void;
}) {
  const { t } = useI18n();
  const [gender, setGender] = useState<"" | "male" | "female">("");
  const [query, setQuery] = useState("");
  const [hideDup, setHideDup] = useState(false);

  const visible = useMemo(() => {
    const q = query.trim().toLowerCase();
    return items.filter(
      (e) =>
        (!gender || e.gender === gender) &&
        (!hideDup || !e.duplicateOf) &&
        (!q || `${e.slotCode}_${pad(e.drawable)} ${e.collection} ${slotName(t, e.slotCode)}`.toLowerCase().includes(q)),
    );
  }, [items, gender, query, hideDup, t]);

  const counts = useMemo(() => {
    let n = 0;
    let tex = 0;
    for (const e of items) {
      const l = selection.get(e.key);
      if (l && l.length) {
        n++;
        tex += l.length;
      }
    }
    return { n, tex, dup: items.filter((e) => e.duplicateOf).length, bad: items.filter((e) => e.problem).length };
  }, [items, selection]);

  const setAll = (on: boolean) => {
    const m = new Map(selection);
    for (const e of visible) {
      if (on && importable(e)) m.set(e.key, e.textures.map((x) => x.letter));
      else m.delete(e.key);
    }
    onChange(m);
  };
  const toggleItem = (e: SourceEntry, on: boolean) => {
    const m = new Map(selection);
    if (on) m.set(e.key, e.textures.map((x) => x.letter));
    else m.delete(e.key);
    onChange(m);
  };
  const toggleLetter = (e: SourceEntry, letter: string) => {
    const m = new Map(selection);
    const cur = new Set(m.get(e.key) ?? []);
    if (cur.has(letter)) cur.delete(letter);
    else cur.add(letter);
    const next = e.textures.map((x) => x.letter).filter((l) => cur.has(l));
    if (next.length) m.set(e.key, next);
    else m.delete(e.key);
    onChange(m);
  };
  const genderLabel = (g: string) => (g === "male" ? t("builder.male") : t("builder.female"));

  return (
    <div className="card stack" style={{ alignItems: "stretch", padding: 0 }}>
      <div style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap", padding: "10px 12px 0" }}>
        <b style={{ marginRight: "auto" }}>
          {t("builder.srcSelected", { n: counts.n, total: items.length, tex: counts.tex })}
        </b>
        <Input
          contentBefore={<Search20Regular />}
          placeholder={t("builder.srcSearch")}
          value={query}
          onChange={(_, d) => setQuery(d.value)}
          style={{ width: 180 }}
        />
        <Dropdown
          aria-label={t("builder.gender")}
          value={gender ? genderLabel(gender) : t("builder.allGenders")}
          selectedOptions={[gender]}
          onOptionSelect={(_, d) => setGender((d.optionValue ?? "") as "" | "male" | "female")}
          style={{ minWidth: 120 }}
        >
          <Option value="">{t("builder.allGenders")}</Option>
          <Option value="male">{t("builder.male")}</Option>
          <Option value="female">{t("builder.female")}</Option>
        </Dropdown>
        {counts.dup > 0 && (
          <Checkbox checked={hideDup} onChange={(_, d) => setHideDup(!!d.checked)} label={t("builder.hideDup", { n: counts.dup })} />
        )}
        <Button size="small" onClick={() => setAll(true)} disabled={disabled}>
          {t("builder.selectVisible")}
        </Button>
        <Button size="small" onClick={() => setAll(false)} disabled={disabled}>
          {t("builder.selectNone")}
        </Button>
      </div>
      {items.some((e) => e.needsGender) && (
        <div role="alert" style={{ display: "flex", gap: 8, alignItems: "center", flexWrap: "wrap", padding: "0 12px" }}>
          <b>{t("builder.askGender", { n: items.filter((e) => e.needsGender).length })}</b>
          <Button size="small" disabled={disabled} onClick={() => answer(items.filter((e) => e.needsGender), "male")}>{t("builder.allMale")}</Button>
          <Button size="small" disabled={disabled} onClick={() => answer(items.filter((e) => e.needsGender), "female")}>{t("builder.allFemale")}</Button>
        </div>
      )}
      {counts.bad > 0 && <div className="muted" style={{ padding: "0 12px" }}>{t("builder.srcProblems", { n: counts.bad })}</div>}
      <div style={{ height: Math.min(420, Math.max(80, visible.length * 40)), display: "flex", flexDirection: "column" }}>
        <VirtualList
          count={visible.length}
          get={(i) => visible[i]}
          version={selection.size + numbers.size}
          render={(e) => {
            if (!e) return null;
            const letters = selection.get(e.key);
            const on = !!letters && letters.length > 0;
            return (
              <div className="list-row" style={{ display: "flex", alignItems: "center", gap: 8, height: 40, padding: "0 12px" }}>
                <Checkbox
                  checked={on ? (letters.length === e.textures.length ? true : "mixed") : false}
                  disabled={disabled || !importable(e)}
                  onChange={(_, d) => toggleItem(e, !!d.checked)}
                  aria-label={`${e.slotCode}_${pad(e.drawable)}`}
                />
                <span className="item-title" style={{ width: 150, flexShrink: 0 }}>
                  <b className="truncate">{itemTitle(t, e)}</b>
                  <span className="mono">{`${e.slotCode}_${pad(e.drawable)}`}</span>
                </span>
                <span className="new-number">{on && numbers.has(e.key) && <>→ <b>{pad(numbers.get(e.key)!)}</b></>}</span>
                {e.needsGender ? (["male", "female"] as const).map((g) => (
                  <Button key={g} size="small" disabled={disabled} onClick={() => answer([e], g)}>{genderLabel(g)}</Button>
                )) : <Badge appearance="tint" shape="rounded">
                  {genderLabel(e.gender)}
                </Badge>}
                <span className="muted truncate" style={{ width: 140 }} title={e.collection}>
                  {e.collection || "—"}
                </span>
                <span style={{ display: "flex", gap: 2, flexWrap: "nowrap", overflow: "hidden" }}>
                  {e.textures.map((x) => (
                    <ToggleButton
                      key={x.letter}
                      size="small"
                      appearance={letters?.includes(x.letter) ? "primary" : "subtle"}
                      checked={!!letters?.includes(x.letter)}
                      disabled={disabled || !importable(e)}
                      onClick={() => toggleLetter(e, x.letter)}
                      title={x.file}
                      style={{ minWidth: 24, padding: 0 }}
                    >
                      {x.letter}
                    </ToggleButton>
                  ))}
                </span>
                <span className="muted" style={{ marginLeft: "auto" }}>
                  {formatBytes(e.modelSize + e.textures.reduce((s, x) => s + x.size, 0))}
                </span>
                {e.duplicateOf && (
                  <Badge color="warning" appearance="tint" title={t("builder.dupOf", { file: e.duplicateOf })}>
                    {t("builder.duplicate")}
                  </Badge>
                )}
                {e.problem && !e.needsGender && (
                  <Badge color="danger" appearance="tint" title={e.problem}>
                    {e.problem}
                  </Badge>
                )}
              </div>
            );
          }}
        />
      </div>
    </div>
  );
}
