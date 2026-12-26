import type { TaskJob } from "$lib/protocol/generated/TaskJob";

export function isFinished(task: TaskJob): boolean {
  return task.status === "done" || task.status === "failed";
}

export class RunHistory {
  private readonly finished = new Map<string, TaskJob>();

  collect(tasks: readonly TaskJob[]): TaskJob[] {
    for (const task of tasks) {
      if (isFinished(task)) this.finished.set(task.id, task);
      else this.finished.delete(task.id);
    }
    const live = tasks.filter((task) => !isFinished(task));
    const ended = [...this.finished.values()].sort((a, b) => (b.finished_at_ms ?? 0) - (a.finished_at_ms ?? 0));
    return [...live, ...ended];
  }
}
