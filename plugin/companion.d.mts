/** Companion host contract. These are read capabilities only. */
export type Unit = "mm" | "in";
export type Process = "linear" | "panel" | "laser" | "plasma" | "waterjet";
export type Point = readonly [number, number];
export type Ring = readonly Point[];
export type Rotation = 0 | 90 | 180 | 270;
export type Lookup = { job_id: string; packet_number: number };
export type Policy = {
  edge: number; kerf: number; web: number;
  prefer_remnants: boolean; search: "multi" | "quick";
};
export type Geometry = {
  id: string; revision: string; material: string;
  section?: string | null; thickness?: number | null;
  length?: number | null; width?: number | null;
  angles?: readonly Rotation[]; outline?: Ring; holes?: readonly Ring[];
};
export type Stock = {
  id: string; kind: "full" | "remnant"; state: "available" | "held"; material: string;
  section?: string | null; thickness?: number | null; length: number; width?: number | null;
};
export type Settings = {
  objective?: "value" | "material"; currency?: string | null;
  handling_micros?: number; credit_bps?: number;
  min_drop_length?: number; min_drop_width?: number;
  clamp_end?: number; max_stages?: number | null;
  curves?: readonly {
    line: string; tolerance: number; outline: readonly number[]; holes?: readonly (readonly number[])[];
  }[];
};
export type Component = {
  component_number: number; item_number: string; part_number: string; uom: string;
};
type ApprovedGeometry = Geometry & { qty?: never; part?: never; order?: never };
export type MappingLine = Component & (
  | { basis: "outside_operation"; reason: string; row?: never }
  | { basis: "outstanding_each"; row: ApprovedGeometry; copies?: never }
  | { basis: "operation_count"; row: ApprovedGeometry; copies: number; authority_revision: string }
);
export type MeasuredPiece = {
  part_number: string; unit: Unit; row: Stock; allowed_lines: readonly string[];
  cost_micros?: number | null; boundary?: Ring | null; keepouts?: readonly Ring[];
};
export type ApprovedCutList = {
  release_id: string; operation_id: string; routing_revision: string;
  assembly_revision: string; geometry_revision: string; stock_revision: string;
  generation_id: string; policy_revision: string;
  process: Process; unit: Unit; policy: Policy; settings?: Settings;
  lines: readonly MappingLine[]; stock: readonly MeasuredPiece[];
};

export type MaterialBalance = {
  component_number: number; uom: string;
  required: string; issued: string; returned: string; scrapped: string;
  outstanding: string; excess: string;
};
export type PacketRead = {
  state: string; reference: string; observed_at?: string | null; valid_until?: string | null;
  packet: {
    document_job_id: string; packet_number: number; preparation_id: string; instance_id: string;
    part_number: string; revision: string; artifact_sha256: string;
  };
  components: readonly Component[];
  release?: {
    release_id: string; job_id: string; state: string; revision: string;
    routing_revision: string; part_number: string;
    operations: readonly { operation_id: string; state: string }[];
  } | null;
  materials?: { observed_at: string; lines: readonly MaterialBalance[] } | null;
};
type Scope = { actor_sid: string; instance_id: string };
type Freshness = { offline: boolean; is_stale: boolean };
type Version = { generation_id: string; policy_revision: string };
type ServiceState = { online: boolean; blocked: boolean; loading: boolean };
type Source = Version & {
  role: string; context: Scope; freshness: Freshness;
  source_check?: { overdue: boolean; outcome: string; checked_at: string | null; last_success_at?: string | null } | null;
};
export type InventoryRead = Source & {
  contract: string;
  result: {
    planning: { as_of_date: string };
    items: readonly {
      partno: string; onhand: number | null; avail: number; planning_eligible_on_hand?: number | null;
    }[];
  };
};
export type Subscribe = (listener: () => void) => () => void;
export type OrderSession<P extends PacketRead> = {
  inspectPacket(lookup: Lookup, signal: AbortSignal): Promise<P>;
  getSnapshot(): ServiceState & {
    basis: (Version & {expected_context: Scope; business_date: string}) | null;
    freshness: Freshness | null;
  };
  subscribe?: Subscribe;
};
export type InventorySession<I extends InventoryRead> = {
  refreshForPlanning(): Promise<boolean>;
  getSnapshot(): ServiceState & { view: I | null; query: unknown; lastRead: string };
  getActorSid(): string | null;
  getSource?(): Source | null;
  subscribe?: Subscribe;
};

export type Verified<P extends PacketRead> = P & {
  state: "verified"; observed_at: string; valid_until: string;
  release: NonNullable<P["release"]>; materials: NonNullable<P["materials"]>;
};
export type Host<P extends PacketRead, I extends InventoryRead> = {
  workOrders: OrderSession<P>; inventory: InventorySession<I>;
  /** A synchronous revision for release, balances, holds, geometry, stock and reservations. */
  getEligibilityVersion(lookup: Lookup): string;
  resolveCutList(context: { packet: Verified<P>; inventory: I; signal: AbortSignal }):
    Promise<ApprovedCutList> | ApprovedCutList;
  now?(): number;
};
export type ReviewInput = {
  review_version: 1;
  request: {
    version: 1; job_id: string; demand_revision: string; stock_revision: string;
    unit: Unit; process: Process; policy: Policy; stock: readonly Stock[];
    parts: readonly (Geometry & { order: string; part: string; qty: number })[];
  };
  settings: Settings & {
    strategy: "optimize";
    stock_rules: readonly {
      stock_id: string; allowed_lines: readonly string[]; cost_micros?: number | null;
      boundary?: Ring | null; keepouts?: readonly Ring[];
    }[];
  };
};
type Bounds = { x: number; y?: number; length: number; width?: number };
type Demand = { line: string; copy: number; part: string; revision: string; order: string };
type StockUse = {
  stock_id: string; kind: string; material: string;
  gross: string; net: string; unused: string;
  cut_span: string | null; stages: number | null; trim: string | null; saw_loss: string | null;
  drops: readonly {
    stock_id: string; reference: string; after_step: number; measure: string;
    bounds: Bounds; meets_minimum: boolean; requires_measurement: true;
  }[];
};
type Quantities = { requested: number; placed: number; missing: number; net: string };
export type Review = {
  review_version: 1; plan_only: true; plan_id: string; method: string;
  gross_optimum_proven: boolean; input: ReviewInput;
  plan: {
    plan_only: true; job_id: string; demand_revision: string; stock_revision: string;
    unit: Unit; process: Process; status: "complete" | "partial" | "unplaced";
    search: { budget_reached: boolean; passes: number; bar_nodes: number };
    summary: {
      requested: number; placed: number; unplaced: number; gross: number; net: number;
      unused: number; stock_used: number; full_used: number; remnants_used: number;
      trim: number; cuts?: number; saw_loss?: number; offcut_measure?: number;
      utilization_pct: number | null; measure_unit: string;
    };
    layouts: readonly {
      stock_id: string; kind: Stock["kind"]; material: string; length: number;
      section?: string; thickness?: number; width?: number; gross: number; net: number;
      utilization_pct: number | null; offcuts: readonly Bounds[];
      placements: readonly (Demand & { bounds: Bounds; angle: Rotation; outline?: Ring; holes?: readonly Ring[] })[];
      cuts: readonly { step: number; axis: "x" | "y"; at: number; before: Bounds; kerf: number }[];
    }[];
    unplaced: readonly (Demand & { reason: string })[];
  };
  report: {
    approximation: { max_error: number; required_edge: number; required_gap: number;
      contours: readonly { line: string; outline: Ring; holes: readonly Ring[] }[] } | null;
    measure_unit: string; currency: string | null; net_cost_micros: string | null;
    stock: readonly StockUse[];
    orders: readonly (Quantities & {
      order: string;
      lines: readonly (Quantities & { line: string; revision: string; part: string })[];
      stock: readonly { stock_id: string; net: string; placed: number }[];
    })[];
  };
};
export type Proposal = {
  source: {
    reference: string; preparation_id: string; packet_number: number; release_id: string;
    revision: string; routing_revision: string; operation_id: string; artifact_sha256: string;
    stock_generation: string; policy_revision: string; business_date: string;
    geometry_revision: string; stock_revision: string; materials_observed_at: string;
    lines: readonly (Component & {
      basis: MappingLine["basis"]; line?: string; revision?: string;
      authority_revision?: string; reason?: string; copies: number | null;
    })[];
    stock: readonly { part_number: string; stock_id: string; unit: Unit }[];
    observed_at: string; valid_until: string; balances: readonly MaterialBalance[];
  };
  review: Review;
};
export type Connection = {
  pull(reference: string, signal?: AbortSignal): Promise<Proposal>;
  current(): Proposal | null;
  withdraw(): void;
  close(): void;
};
type Result = Review | { error: string };
export declare function connectCompanion<P extends PacketRead, I extends InventoryRead>(
  options: Host<P,I> & {
    bytes: WebAssembly.Module | BufferSource;
    /** Optional external candidate, replayed against the bundled engine. */
    review?(input: ReviewInput, signal: AbortSignal): Promise<Result> | Result;
  }
): Connection;
