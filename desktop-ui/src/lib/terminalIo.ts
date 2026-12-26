export const ACK_BATCH_BYTES = 32 * 1024;

export function checkoutCommand(branch: string): string {
  return `git checkout '${branch.replaceAll("'", "'\\''")}'`;
}

// ADR 0019
export function createAckSender(send: (bytes: number) => void): (bytes: number) => void {
  let drawn = 0;
  return (bytes) => {
    drawn += bytes;
    if (drawn < ACK_BATCH_BYTES) return;
    send(drawn);
    drawn = 0;
  };
}
