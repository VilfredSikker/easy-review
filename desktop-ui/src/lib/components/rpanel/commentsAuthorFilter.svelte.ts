class CommentsAuthorFilter {
  private value = $state<{ author: string; tab: string | null } | null>(null);

  authorFor(tab: string | null): string | null {
    return this.value && this.value.tab === tab ? this.value.author : null;
  }

  set(author: string | null, tab: string | null) {
    this.value = author ? { author, tab } : null;
  }
}

export const commentsAuthorFilter = new CommentsAuthorFilter();
