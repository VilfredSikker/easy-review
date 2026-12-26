const OPEN_PAREN = 40;
const CLOSE_PAREN = 41;
const WORD = /\w/;

function endsEntity(text: string, end: number): boolean {
  let at = end - 2;
  while (at >= 0 && WORD.test(text[at])) at--;
  if (at === end - 2) return false;
  if (text[at] === "#") at--;
  return text[at] === "&";
}

export function trimUrlTail(url: string, punctuation: string): string {
  let unbalanced = 0;
  for (let i = 0; i < url.length; i++) {
    const code = url.charCodeAt(i);
    if (code === CLOSE_PAREN) unbalanced++;
    else if (code === OPEN_PAREN) unbalanced--;
  }
  let end = url.length;
  while (end > 0) {
    const last = url[end - 1];
    if (last === ")") {
      if (unbalanced <= 0) break;
      unbalanced--;
    } else if (!punctuation.includes(last) || (last === ";" && endsEntity(url, end))) {
      break;
    }
    end--;
  }
  return url.slice(0, end);
}

export function trimSlashes(path: string): string {
  let end = path.length;
  while (end > 0 && path[end - 1] === "/") end--;
  return path.slice(0, end);
}
