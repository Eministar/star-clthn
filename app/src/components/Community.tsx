import { Button } from "@fluentui/react-components";
import { Bug20Regular, PeopleCommunity20Regular, PeopleCommunity24Regular } from "@fluentui/react-icons";
import { openUrl } from "@tauri-apps/plugin-opener";
import { errorMessage } from "../api";
import { useI18n } from "../i18n";
import { useApp } from "../state";
import { Card } from "./common";

const DISCORD = "https://discord.gg/c9kZaJk5z9";
const ISSUES = "https://github.com/Eministar/star-clthn/issues";

export function useCommunity() {
  const app = useApp();
  const go = (url: string) => () => void openUrl(url).catch((e) => app.notify("error", errorMessage(e)));
  return { discord: go(DISCORD), issues: go(ISSUES) };
}

export function CommunityCard() {
  const { t } = useI18n();
  const { discord, issues } = useCommunity();
  return <Card icon={<PeopleCommunity24Regular />} title={t("community.title")} description={t("community.text")}>
    <Button icon={<Bug20Regular />} onClick={issues}>{t("community.issues")}</Button>
    <Button icon={<PeopleCommunity20Regular />} onClick={discord}>Discord</Button>
  </Card>;
}
