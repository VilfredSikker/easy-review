import type { ProjectView } from "$lib/pageTypes";

const project = (over: Partial<ProjectView> & Pick<ProjectView, "id" | "name">): ProjectView => ({
  root_path: `/Users/dev/code/${over.name}`,
  remote: null,
  is_active: false,
  local_branches: [],
  auto_branches: [],
  saved_prs: [],
  my_prs: [],
  prs_to_review: [],
  recent_prs: [],
  recently_merged: [],
  auto_triage_max_diff_kb: 0,
  review_ignore_globs: [],
  ...over,
});

export const nineProjects: ProjectView[] = [
  project({
    id: "p-harbor",
    name: "harbor",
    remote: "git@github.com:northwind/harbor.git",
    is_active: true,
    auto_triage_max_diff_kb: 500,
    review_ignore_globs: ["pnpm-lock.yaml", "dist/**", "*.snap"],
  }),
  project({ id: "p-lantern", name: "lantern", remote: "northwind/lantern" }),
  project({
    id: "p-quarry",
    name: "quarry",
    remote: "northwind/quarry",
    review_ignore_globs: ["Cargo.lock"],
  }),
  project({
    id: "p-ledger",
    name: "ledger-sync",
    root_path: "/Users/dev/code/clients/acme/ledger-sync",
    remote: "acme-labs/ledger-sync",
    auto_triage_max_diff_kb: 1200,
  }),
  project({ id: "p-kiln", name: "kiln", remote: null }),
  project({
    id: "p-otter",
    name: "otter-notes",
    remote: "northwind/otter-notes",
    review_ignore_globs: ["*.min.js", "vendor/**"],
  }),
  project({ id: "p-ui", name: "pattern-library", remote: "northwind/pattern-library" }),
  project({
    id: "p-remote",
    name: "acme-labs/billing-service-monorepo",
    root_path: "",
    remote: "acme-labs/billing-service-monorepo",
    remote_only: true,
    review_ignore_globs: ["generated/**"],
  }),
  project({ id: "p-coord", name: "2.0.0-release-coordinator", remote: "northwind/release-coordinator" }),
];
