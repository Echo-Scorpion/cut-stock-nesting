# Cutstock for the Companion work-order screen

Use this read-only plugin when the host can verify a packet, its release, the selected operation, an approved cut list and individually measured stock. The same planner can also run [offline](../index.html). Cutstock owns the preview. The host owns authorization, current inventory, reservations, release and posting.

## What to provide

Use [the TypeScript declarations](companion.d.mts) as the boundary. The [fictional host](demo/fictional.mjs) demonstrates the session calls. Its work order needs six rails. Two have been issued and one returned, leaving five to place on one measured bar. No credentials, service addresses, database files or host build artifacts belong here.

| Host capability | Responsibility |
| --- | --- |
| `workOrders` | An authorized individual session with `inspectPacket({job_id, packet_number}, signal)` and `getSnapshot()`. Use the full printed WO reference. The packet number must be 001–500. |
| `inventory` | A filtered, versioned session with `refreshForPlanning()`, `getSnapshot()` and `getActorSid()`. Both sessions must agree on acting user, instance, business date, generation and policy. A successful, current source check is required. |
| `resolveCutList` | Supply an [ApprovedCutList](companion.d.mts) for this operation from a trusted source. Include release, assembly, routing, geometry, policy and stock revisions. Bind each component and measured piece explicitly. |
| `getEligibilityVersion` | Return a synchronous, nonempty version for the current authorization, packet, release, movements, holds, geometry, eligible physical pieces and reservations. A change to any of these must change the version. Do not use a constant or a timer. |
| `subscribeEligibility` | For the panel, signal an invalidation immediately when relevant authority or material changes. Return the unsubscribe function. The session subscriptions can provide additional invalidation. |
| `bytes` | The matching [WebAssembly engine](../web/cutstock.wasm) as a compiled module or binary buffer. The host loads it from its own approved asset bundle. |

The adapter needs an approved geometry and physical-stock resolver from the host. Packet component names and bin totals alone cannot establish shape, turns, section, piece identity or reservations. The fixture demonstrates this interface without adding an ERP endpoint or connecting to a live service.

## Mount the panel

Keep `panel.mjs`, `companion.mjs`, `runtime.mjs` and `worker.mjs` together. The runtime is included. In a development checkout, regenerate it with `python -B build.py`. Serve the module worker from the corresponding local asset directory. The host must allow the packaged scripts, WebAssembly and worker under its own content security policy. Provide its style nonce if required.

```js
import {mountCutstock} from "./plugin/panel.mjs";

export function addPlanner(element, sessions, authority, wasmBytes) {
  return mountCutstock(element, {
    workOrders: sessions.workOrders,
    inventory: sessions.inventory,
    bytes: wasmBytes,
    resolveCutList: context => authority.approvedCuts(context),
    getEligibilityVersion: lookup => authority.version(lookup),
    subscribeEligibility: notify => authority.onChange(notify)
  });
}
```

Pass a dedicated empty mount element. The panel uses a shadow root. Operators can enter a reference or the host can invoke `panel.pull(printedReference)`. The panel revalidates the answer before display and returns null when it cannot show one. Call `panel.withdraw()` when leaving the selected order and `panel.close()` at teardown. These actions invalidate the preview, cancel work and, on close, release subscriptions and worker resources.

## Direct programmatic reads

```js
import {connectCompanion} from "./plugin/companion.mjs";

export async function previewOnce(host, printedReference, signal, inspect) {
  const session = connectCompanion(host);
  try {
    const answer = await session.pull(printedReference, signal);
    if (session.current() === answer) inspect(answer);
  } finally {
    session.close();
  }
}
```

The one-shot callback is for immediate inspection. A persistent display should use the panel or retain a live connection, clear the view on every relevant source notification and recheck `current()` through the validity deadline. A pull may reject. Clear prior content before calling it and on any read, validation or cancellation error. The connection re-reads packet and inventory after planning. A superseded request, changed evidence, expired packet, unavailable source or changed scope invalidates the answer. Keep proposal and source evidence in the active authorized view.

The optional direct `review(input, signal)` callback can propose a result from the same native release. The plugin also computes a local WebAssembly answer and requires agreement on the entire checked response. Supplying a callback alone cannot replace the local verifier.

## Map quantities without inference

Each component must appear once with the corresponding item number, part number, component number and unit. Choose its basis explicitly.

- `outstanding_each` accepts whole EA copies. Posted decimal strings reconcile as required minus issued plus returns plus scrap. Positive balance is outstanding. The magnitude of negative balance is excess. This arithmetic uses integers scaled to nine decimal places.
- `operation_count` requires an authorized whole-copy count and an authority revision. Use this for a conversion, partial operation or replacement explicitly approved by the ERP.
- `outside_operation` records a reason for exclusion. A posted balance is never silently reassigned to another component.

Zero active copies do not create a new line. For active rows supply the line ID, revision, material and permitted geometry. The adapter derives part, order and quantity from source records. Retain the separate `source` evidence alongside `review`. Posted movements, on-hand quantities, planning availability and any calculated shortage describe different facts.

For each measured stock row, supply one physical ID, a matching unit and Inventory part number, state, dimensions and a list of eligible line IDs. An empty list protects the piece from every line. The selected Inventory view must resolve the part unambiguously. An explicit nonpositive eligible quantity contradicts an available piece. A positive aggregate never creates physical bars or sheets. New drop references require separate verification and measurement before the ERP may assign inventory identities.

## Verify from a development checkout without operational data

From the project root, run `node --test tests/companion.test.mjs` and `node tests/plugin-browser.cjs`. The browser test uses a local Chromium installation and Playwright Core. It mounts the panel in a fictional session and verifies withdrawal when a source changes.

To try the [demonstration](demo/index.html) from an extracted evaluation package, run `python -B -m http.server 8000 --bind 127.0.0.1` in that package directory. Open `http://127.0.0.1:8000/plugin/demo/`, pull the example work order and choose **Hold operation**. The current proposal should disappear. Stop the local server with Ctrl+C when finished. Only serve a directory containing the demonstration and public files.

Typed compatibility and real host session checks require a separately authorized checkout and local test adapters. These optional checks are outside the public package.

No deployment is implied by these checks. The ERP owner still decides how to expose approved cut lists, register the panel and authorize any release.
