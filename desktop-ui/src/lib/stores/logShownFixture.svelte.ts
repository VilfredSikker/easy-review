import type { TabKey } from "$lib/protocol/generated/TabKey";

let open = $state(false);
let key = $state<TabKey | null>(1);

export const logPage = {
  open: (): boolean => open,
  activeKey: (): TabKey | null => key,
  setOpen: (next: boolean): void => {
    open = next;
  },
  setKey: (next: TabKey | null): void => {
    key = next;
  },
};
