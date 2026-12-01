import type { InboxCategoryId } from "$lib/inboxCategories";
import type { InboxReadFilter } from "$lib/inboxThreads";

class InboxViewState {
  read = $state<InboxReadFilter>("all");
  projectId = $state<"all" | string>("all");
  category = $state<"all" | InboxCategoryId>("all");
  selectedKey = $state<string | null>(null);
}

export const inboxView = new InboxViewState();
