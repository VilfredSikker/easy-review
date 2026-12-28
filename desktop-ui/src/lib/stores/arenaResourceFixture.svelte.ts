let version = $state<number | null>(null);

export const jobsFixture = {
  jobsVersion: (): number | null => version,
  move: (): void => {
    version = (version ?? 0) + 1;
  },
};
