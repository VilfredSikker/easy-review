// ADR 0170
const GITHUB_IMAGE_HOSTS = new Set([
  "github.com",
  "avatars.githubusercontent.com",
  "camo.githubusercontent.com",
  "objects.githubusercontent.com",
  "raw.githubusercontent.com",
  "user-images.githubusercontent.com",
  "private-user-images.githubusercontent.com",
]);

export function isGithubImageHost(host: string): boolean {
  return GITHUB_IMAGE_HOSTS.has(host.toLowerCase());
}

export function blockedImageLabel(host: string): string {
  return `Image from ${host} not loaded`;
}

export function blockedImageLink(src: string, host: string, alt: string | null, className: string, insideLink = false): HTMLElement {
  if (insideLink) {
    const label = document.createElement("span");
    label.className = className;
    label.textContent = blockedImageLabel(host);
    if (alt) label.title = alt;
    return label;
  }
  const link = document.createElement("a");
  link.href = src;
  link.className = className;
  link.rel = "noopener noreferrer";
  link.target = "_blank";
  link.textContent = blockedImageLabel(host);
  if (alt) link.title = alt;
  return link;
}
