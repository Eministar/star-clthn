import { Menu, MenuItem } from "@tauri-apps/api/menu";

/** Shows a native Windows context menu at the cursor position. */
export async function showNativeMenu(items: { text: string; action: () => void; enabled?: boolean }[]) {
  const menu = await Menu.new({
    items: await Promise.all(
      items.map((i) => MenuItem.new({ text: i.text, enabled: i.enabled ?? true, action: () => i.action() })),
    ),
  });
  await menu.popup();
}
