import { Menu, MenuItem, PredefinedMenuItem, PredefinedMenuItemOptions, Submenu } from "@tauri-apps/api/menu";
import { Key, T } from "../i18n";
import { PageId } from "../state";

const APP = "STAR Clothing Manager";

export interface MenuActions {
  navigate: (page: PageId) => void;
  newProject: () => void;
  openProject: () => void;
  toggleSidebar: () => void;
}

/** The menu bar every Mac app has. It also provides ⌘C/⌘V/⌘Z in text fields. */
export async function installMenuBar(t: T, lang: "de" | "en", pages: { id: PageId; key: Key }[], on: MenuActions) {
  const l = (de: string, en: string) => (lang === "de" ? de : en);
  const item = (text: string, accelerator: string | undefined, action: () => void) => MenuItem.new({ text, accelerator, action });
  const std = (kind: PredefinedMenuItemOptions["item"], text?: string) => PredefinedMenuItem.new({ item: kind, text });
  const line = () => std("Separator");
  const sub = async (text: string, items: Promise<MenuItem | PredefinedMenuItem>[]) =>
    Submenu.new({ text, items: await Promise.all(items) });

  const menu = await Menu.new({
    items: await Promise.all([
      sub(APP, [
        std({ About: { name: APP } }, l(`Über ${APP}`, `About ${APP}`)),
        item(l("Nach Updates suchen …", "Check for Updates…"), undefined, () => on.navigate("settings")),
        line(),
        item(l("Einstellungen …", "Settings…"), "Cmd+,", () => on.navigate("settings")),
        line(),
        std("Services", l("Dienste", "Services")),
        line(),
        std("Hide", l(`${APP} ausblenden`, `Hide ${APP}`)),
        std("HideOthers", l("Andere ausblenden", "Hide Others")),
        std("ShowAll", l("Alle einblenden", "Show All")),
        line(),
        std("Quit", l(`${APP} beenden`, `Quit ${APP}`)),
      ]),
      sub(l("Ablage", "File"), [
        item(l("Neues Projekt …", "New Project…"), "Cmd+N", on.newProject),
        item(l("Projekt öffnen …", "Open Project…"), "Cmd+O", on.openProject),
        line(),
        std("CloseWindow", l("Fenster schließen", "Close Window")),
      ]),
      sub(l("Bearbeiten", "Edit"), [
        std("Undo", l("Widerrufen", "Undo")),
        std("Redo", l("Wiederholen", "Redo")),
        line(),
        std("Cut", l("Ausschneiden", "Cut")),
        std("Copy", l("Kopieren", "Copy")),
        std("Paste", l("Einsetzen", "Paste")),
        std("SelectAll", l("Alles auswählen", "Select All")),
      ]),
      sub(l("Darstellung", "View"), [
        ...pages.map((p, i) => item(t(p.key), i < 9 ? `Cmd+${i + 1}` : undefined, () => on.navigate(p.id))),
        line(),
        item(l("Seitenleiste ein-/ausblenden", "Toggle Sidebar"), "Ctrl+Cmd+S", on.toggleSidebar),
        std("Fullscreen", l("Vollbildmodus", "Enter Full Screen")),
      ]),
      sub(l("Fenster", "Window"), [
        std("Minimize", l("Im Dock ablegen", "Minimize")),
        std("Maximize", l("Zoomen", "Zoom")),
      ]),
    ]),
  });
  await menu.setAsAppMenu();
}
