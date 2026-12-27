import { useState } from "react";
import { Button } from "@fluentui/react-components";
import { Games20Regular } from "@fluentui/react-icons";
import { invoke } from "@tauri-apps/api/core";
import { errorMessage } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";

/** Queues an Inspector try-on for the given parts, saved or not. */
export function GameTestButton({ picks, size }: { picks: { itemId: number; variantId?: number }[]; size?: "small" }) {
  const app = useApp();
  const { t } = useI18n();
  const [busy, setBusy] = useState(false);
  const test = async () => {
    setBusy(true);
    try {
      const { running } = await invoke<{ running: boolean }>("inspector_control", { action: "status" });
      if (!running) {
        app.notify("warning", t("game.failed"), t("game.offline"));
        app.navigate("integrations", { tab: "inspector" });
        return;
      }
      await invoke("inspector_control", { action: "queue", input: { action: "apply", photo: false, projectId: app.project?.id, picks } });
      app.notify("success", t("game.done"), "/starinspect apply");
    } catch (e) {
      app.notify("error", t("game.failed"), errorMessage(e));
    } finally {
      setBusy(false);
    }
  };
  return <Button size={size} appearance={size && "subtle"} icon={<Games20Regular />}
    disabled={busy || !picks.length} title={t("game.hint")} onClick={() => void test()}>
    {t("game.test")}
  </Button>;
}
