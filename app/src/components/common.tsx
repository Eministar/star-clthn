import { createContext, ReactNode, useContext } from "react";
import { createPortal } from "react-dom";
import { Button, Menu, MenuItem, MenuList, MenuPopover, MenuTrigger, Tab, TabList, tokens } from "@fluentui/react-components";
import {
  ArrowImport24Regular,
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

/** `hint`: one plain sentence saying what the page is for. */
export function PageTitle({ children, actions, hint }: { children: ReactNode; actions?: ReactNode; hint?: ReactNode }) {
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
    <header style={{ marginBottom: 20 }}>
      <div style={{ display: "flex", alignItems: "center", gap: 12 }}>
        <h1 className="page-title" style={{ margin: 0, flex: 1 }}>
          {children}
        </h1>
        {actions}
      </div>
      {hint && <p className="page-hint muted">{hint}</p>}
    </header>
  );
}

/** The one import control: folder or single files into the open project. */
export function ImportMenu({ primary }: { primary?: boolean }) {
  const { t } = useI18n();
  const app = useApp();
  return (
    <Menu>
      <MenuTrigger disableButtonEnhancement>
        <Button appearance={primary ? "primary" : "secondary"} icon={<ArrowImport24Regular />}>
          {t("home.import")}
        </Button>
      </MenuTrigger>
      <MenuPopover>
        <MenuList>
          <MenuItem onClick={() => app.pickAndImport(true)}>{t("home.importFolder")}</MenuItem>
          <MenuItem onClick={() => app.pickAndImport(false)}>{t("home.importFiles")}</MenuItem>
        </MenuList>
      </MenuPopover>
    </Menu>
  );
}

/** Project textures and the file editor are two views of the same area. */
export function TextureTabs({ page }: { page: "textures" | "studio" }) {
  const { t } = useI18n();
  const app = useApp();
  return (
    <TabList
      selectedValue={page}
      onTabSelect={(_, d) => app.navigate(d.value as "textures" | "studio")}
      style={{ margin: "-8px 0 12px -12px", flexShrink: 0 }}
    >
      <Tab value="textures">{t("textures.tabProject")}</Tab>
      <Tab value="studio">{t("textures.tabFile")}</Tab>
    </TabList>
  );
}

/** Two ways to make pictures: the 3D store and product pictures from templates. */
export function ShowroomTabs({ page }: { page: "showroom" | "marketing" }) {
  const { t } = useI18n();
  const app = useApp();
  return (
    <TabList
      selectedValue={page}
      onTabSelect={(_, d) => app.navigate(d.value as "showroom" | "marketing")}
      style={{ margin: "-8px 0 12px -12px", flexShrink: 0 }}
    >
      <Tab value="showroom">{t("nav.showroom")}</Tab>
      <Tab value="marketing">{t("nav.marketing")}</Tab>
    </TabList>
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
      <Button appearance="primary" onClick={() => app.pickPack()}>
        {t("home.openPack")}
      </Button>
      <Button appearance="transparent" onClick={() => app.navigate("home")}>
        {t("common.goToStart")}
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
    <div
      className={"card" + (onClick ? " clickable" : "")}
      onClick={onClick}
      role={onClick ? "button" : undefined}
      tabIndex={onClick ? 0 : undefined}
      onKeyDown={onClick && ((e) => e.target === e.currentTarget && (e.key === "Enter" || e.key === " ") && (e.preventDefault(), onClick()))}
    >
      {icon && <span style={{ display: "flex", fontSize: 20 }}>{icon}</span>}
      <div className="card-text">
        <span>{title}</span>
        {description && <span className="card-desc">{description}</span>}
      </div>
      {children}
    </div>
  );
}
