import { createContext, ReactNode, useContext } from "react";
import { createPortal } from "react-dom";
import { Button, tokens } from "@fluentui/react-components";
import {
  DismissCircle20Filled,
  ErrorCircle20Filled,
  Folder24Regular,
  Info20Filled,
  Lightbulb20Filled,
  Warning20Filled,
} from "@fluentui/react-icons";
import { useI18n } from "../i18n";
import { useApp } from "../state";

/** macOS: page title and actions live in the window toolbar. */
export const ToolbarSlot = createContext<HTMLElement | null>(null);

export function PageTitle({ children, actions }: { children: ReactNode; actions?: ReactNode }) {
  const slot = useContext(ToolbarSlot);
  if (slot) {
    return createPortal(
      <>
        <h1 className="page-title" data-tauri-drag-region>
          {children}
        </h1>
        {actions && <div className="mac-toolbar-actions">{actions}</div>}
      </>,
      slot,
    );
  }
  return (
    <div style={{ display: "flex", alignItems: "center", gap: 12, marginBottom: 20 }}>
      <h1 className="page-title" style={{ margin: 0, flex: 1 }}>
        {children}
      </h1>
      {actions}
    </div>
  );
}

export function NoProject() {
  const { t } = useI18n();
  const app = useApp();
  return (
    <div className="empty">
      <Folder24Regular style={{ fontSize: 40 }} />
      <div style={{ fontSize: 16, fontWeight: 600, color: tokens.colorNeutralForeground1 }}>{t("common.noProject")}</div>
      <div>{t("common.noProjectHint")}</div>
      <Button appearance="primary" onClick={() => app.navigate("projects")}>
        {t("common.goToProjects")}
      </Button>
    </div>
  );
}

export const severityColor = [
  tokens.colorPaletteRedForeground1,
  tokens.colorPaletteRedForeground3,
  tokens.colorPaletteMarigoldForeground1,
  tokens.colorBrandForeground1,
  tokens.colorNeutralForeground3,
];

export function SeverityIcon({ severity }: { severity: number }) {
  const style = { color: severityColor[severity] ?? severityColor[4], flexShrink: 0 };
  switch (severity) {
    case 0:
      return <DismissCircle20Filled style={style} />;
    case 1:
      return <ErrorCircle20Filled style={style} />;
    case 2:
      return <Warning20Filled style={style} />;
    case 3:
      return <Lightbulb20Filled style={style} />;
    default:
      return <Info20Filled style={style} />;
  }
}

export function Card({
  icon,
  title,
  description,
  children,
  onClick,
}: {
  icon?: ReactNode;
  title: ReactNode;
  description?: ReactNode;
  children?: ReactNode;
  onClick?: () => void;
}) {
  return (
    <div className={"card" + (onClick ? " clickable" : "")} onClick={onClick} role={onClick ? "button" : undefined}>
      {icon && <span style={{ display: "flex", fontSize: 20 }}>{icon}</span>}
      <div className="card-text">
        <span>{title}</span>
        {description && <span className="card-desc">{description}</span>}
      </div>
      {children}
    </div>
  );
}
