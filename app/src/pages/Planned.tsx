import { Badge } from "@fluentui/react-components";
import { Clock24Regular } from "@fluentui/react-icons";
import { Key, useI18n } from "../i18n";
import { PageTitle } from "../components/common";

type Kind = "studio" | "preview" | "builder" | "integrations";

/**
 * Explicit "not available yet" page. No placeholder controls – the feature is
 * described together with the technical prerequisite it is waiting for.
 */
export function PlannedPage({ kind, milestone }: { kind: Kind; milestone: number }) {
  const { t } = useI18n();
  const title = t(`nav.${kind}` as Key);
  return (
    <div className="page">
      <PageTitle>{title}</PageTitle>
      <div className="card" style={{ alignItems: "flex-start", maxWidth: 760 }}>
        <Clock24Regular style={{ flexShrink: 0 }} />
        <div className="card-text" style={{ gap: 8 }}>
          <span style={{ display: "flex", alignItems: "center", gap: 8 }}>
            <b>{t("planned.notAvailable")}</b>
            <Badge appearance="tint" color="informative" shape="rounded">
              {t("planned.milestone", { n: milestone })}
            </Badge>
          </span>
          <span className="muted">{t(`planned.${kind}` as Key)}</span>
          <span className="card-desc">
            {t("planned.dependsOn")}: {t(`planned.dep.${kind}` as Key)}
          </span>
        </div>
      </div>
    </div>
  );
}
