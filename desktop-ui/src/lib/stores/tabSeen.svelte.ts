let seen = $state<Record<number, string>>({});

// ADR 0184
function markSeen(idx: number, token: string) {
  if (seen[idx] === token) return;
  seen = { ...seen, [idx]: token };
}

// ADR 0184
function hasUnseen(idx: number, token: string): boolean {
  if (!token) return false;
  if (!(idx in seen)) return false;
  return seen[idx] !== token;
}

export const tabSeen = {
  markSeen,
  hasUnseen,
};
