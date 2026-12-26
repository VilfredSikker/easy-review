import { createSubscriber } from "svelte/reactivity";

export function dayClock(now: () => Date): () => Date {
  const subscribe = createSubscriber((update) => {
    let timer: ReturnType<typeof setTimeout>;
    const arm = () => {
      const at = now();
      const next = new Date(at.getFullYear(), at.getMonth(), at.getDate() + 1);
      timer = setTimeout(() => {
        update();
        arm();
      }, next.getTime() - at.getTime());
    };
    arm();
    return () => clearTimeout(timer);
  });
  return () => {
    subscribe();
    return now();
  };
}
