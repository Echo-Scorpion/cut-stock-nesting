import type { Host, InventoryRead, PacketRead, Proposal, Subscribe } from "./companion.mjs";

export type CutstockPanel = {
  pull(reference?: string): Promise<Proposal | null>;
  current(): Proposal | null;
  withdraw(): void;
  close(): void;
};
export declare function mountCutstock<P extends PacketRead, I extends InventoryRead>(
  container: HTMLElement,
  options: Host<P,I> & {
    bytes: WebAssembly.Module | BufferSource;
    subscribeEligibility: Subscribe;
    reference?: string;
    nonce?: string;
    createWorker?: () => Worker;
  }
): CutstockPanel;
