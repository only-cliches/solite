// node_modules/@solidjs/signals/dist/prod/core/error.js
var NotReadyError = class extends Error {
  constructor(r) {
    const o = Error;
    const t = o.stackTraceLimit;
    if (t) o.stackTraceLimit = 0;
    super();
    if (t) o.stackTraceLimit = t;
    this.source = r;
  }
};
var StatusError = class extends Error {
  constructor(r, o) {
    try {
      var t = String(o instanceof Error ? o.message : o);
    } catch {
    }
    super(t, {
      cause: o
    });
    this.source = r;
  }
};
function unwrapStatusError(r) {
  return r instanceof StatusError ? r.cause : r;
}

// node_modules/@solidjs/signals/dist/prod/core/constants.js
var REACTIVE_NONE = 0;
var REACTIVE_CHECK = 1 << 0;
var REACTIVE_DIRTY = 1 << 1;
var REACTIVE_RECOMPUTING_DEPS = 1 << 2;
var REACTIVE_IN_HEAP = 1 << 3;
var REACTIVE_IN_HEAP_HEIGHT = 1 << 4;
var REACTIVE_ZOMBIE = 1 << 5;
var REACTIVE_DISPOSED = 1 << 6;
var REACTIVE_JOINED = 1 << 7;
var REACTIVE_SNAPSHOT_STALE = 1 << 8;
var REACTIVE_LAZY = 1 << 9;
var REACTIVE_MANUAL_WRITE = 1 << 10;
var REACTIVE_FRAME_READ = 1 << 11;
var REACTIVE_MISSED_WAKE = 1 << 12;
var REACTIVE_REASK = 1 << 13;
var REACTIVE_STAGED_READ = 1 << 14;
var REACTIVE_PROBED = 1 << 15;
var REACTIVE_LANE_DIRTY = 1 << 16;
var REACTIVE_LANE_READ = 1 << 17;
var REACTIVE_SCREEN_READ = 1 << 18;
var REACTIVE_PROBE_UNANSWERED = 1 << 19;
var REACTIVE_WINDOW = 1 << 21;
var REACTIVE_AHEAD = 1 << 20;
var REACTIVE_RELEASE_AFTER = 1 << 22;
var REACTIVE_OWNER_READS = 1 << 23;
var WINDOW_KINDS = 24;
var CONFIG_OWNED_WRITE = 1 << 0;
var CONFIG_NO_SNAPSHOT = 1 << 1;
var CONFIG_TRANSPARENT = 1 << 2;
var CONFIG_IN_SNAPSHOT_SCOPE = 1 << 3;
var CONFIG_CHILDREN_FORBIDDEN = 1 << 4;
var CONFIG_AUTO_DISPOSE = 1 << 5;
var CONFIG_SYNC = 1 << 6;
var CONFIG_STAGED = 1 << 7;
var CONFIG_HELD = 1 << 8;
var CONFIG_HELD_FRAME = 1 << 20;
var CONFIG_INPUTS_PUBLISHED = 1 << 10;
var CONFIG_OVERRIDE = 1 << 11;
var CONFIG_SLOT_NODE = 1 << 12;
var CONFIG_MANUAL_WRITE = 1 << 18;
var CONFIG_STAGED_ERROR = 1 << 21;
var CONFIG_GUESS = 1 << 13;
var CONFIG_VERDICT = 1 << 15;
var CONFIG_REDERIVE = 1 << 14;
var CONFIG_LAGS = 1 << 19;
var CONFIG_AUTHORITATIVE = 1 << 17;
var CONFIG_HAS_SNAPSHOT = 1 << 9;
var CONFIG_FRESH_READ = 1 << 16;
var CONFIG_PROMOTED = 1 << 22;
var CONFIG_FRAME = 1 << 23;
var CONFIG_MOUNT_AHEAD = 1 << 24;
var CONFIG_ASYNC = 1 << 29;
var CONFIG_OWN_PROBE = REACTIVE_WINDOW << 9;
var CONFIG_AHEAD = REACTIVE_AHEAD << 11;
var STATUS_NONE = 0;
var STATUS_PENDING = 1 << 0;
var STATUS_ERROR = 1 << 1;
var STATUS_UNINITIALIZED = 1 << 2;
var STATUS_NO_VALUE = 1 << 3;
var CAUGHT_REARMED = 2;
var EFFECT_RENDER = 1;
var EFFECT_USER = 2;
var EFFECT_TRACKED = 3;
var NOT_PENDING = {};
var NO_SNAPSHOT = {};
var SUPPORTS_PROXY = typeof Proxy === "function";
var defaultContext = {};
var $REFRESH = /* @__PURE__ */ Symbol("refresh");
var NewSet = Set;

// node_modules/@solidjs/signals/dist/prod/core/owner.js
function markDisposal(e) {
  let n = e.pe;
  while (n) {
    n.R |= REACTIVE_ZOMBIE;
    markDisposal(n);
    n = n.Ge;
  }
}
function dispose(e) {
  e.l &= ~CONFIG_AUTO_DISPOSE;
  unobserved(e);
}
var cleanupError;
function runCleanup(e) {
  try {
    e();
  } catch (e2) {
    cleanupError ||= [e2];
    schedule();
  }
}
function rethrowCleanupError(e) {
  const n = cleanupError;
  cleanupError = void 0;
  if (n && !e) throw n[0];
}
function disposeChildren(e, n = false, r) {
  const t = e.R;
  if (t & REACTIVE_DISPOSED) return;
  if (n) {
    if (!r && e.T !== null && (e.T.me !== null || e.T.Le !== null)) disposeChildren(e, false, true);
    e.R = t | REACTIVE_DISPOSED;
    if (e.X) {
      clearInFlight(e);
      if (e.m & STATUS_PENDING && e.T?.Re != null || t & REACTIVE_FRAME_READ || pendingNodes.length) schedule();
    }
  }
  let l = r ? e.T.me : e.pe;
  if (r) e.T.me = null;
  else e.pe = null;
  while (l) {
    l.l &= ~CONFIG_AUTO_DISPOSE;
    deleteFromHeap(l, dirtyQueue);
    clearDeps(l);
    l.Me = l;
    disposeChildren(l, true);
    l = l.Ge;
  }
  if (!r) e.be = 0;
  if (n && !r && !(t & REACTIVE_ZOMBIE) && e._parent !== null && !(e._parent.R & REACTIVE_DISPOSED)) {
    const n2 = e.Me;
    const r2 = e.Ge;
    if (n2 !== null) n2.Ge = r2;
    else e._parent.pe = r2;
    if (r2 !== null) r2.Me = n2;
    e.Me = null;
  }
  runDisposal(e, r);
  if (n && e.ze) {
    const n2 = e.ze;
    e.ze = void 0;
    runCleanup(n2);
  }
}
function linkChild(e, n) {
  const r = e.pe;
  n.Me = null;
  n.Ge = r;
  if (r !== null) r.Me = n;
  e.pe = n;
}
function runDisposal(e, n) {
  const r = n ? e.T.Le : e.ke;
  if (!r) return;
  if (n) e.T.Le = null;
  else e.ke = null;
  if (Array.isArray(r)) {
    for (let e2 = r.length - 1; e2 >= 0; e2--) {
      runCleanup(r[e2]);
    }
  } else {
    runCleanup(r);
  }
}
function childId(e, n) {
  while (e.l & CONFIG_TRANSPARENT && e._parent) e = e._parent;
  if (e.id != null) return formatId(e.id, n ? e.be++ : e.be);
  throw new Error();
}
function getNextChildId(e) {
  return childId(e, true);
}
function inheritId(e, n, r) {
  return e?.id ?? (n ? r?.id : r?.id != null ? getNextChildId(r) : void 0);
}
function formatId(e, n) {
  const r = n.toString(36), t = r.length - 1;
  return e + (t ? String.fromCharCode(64 + t) : "") + r;
}
function getObserver() {
  return tracking ? context : null;
}
function getOwner() {
  return context;
}
function cleanup(e, n = context) {
  if (!n) return e;
  if (!n.ke) n.ke = e;
  else if (Array.isArray(n.ke)) n.ke.push(e);
  else n.ke = [n.ke, e];
  return e;
}
function isDisposed(e) {
  return !!(e.R & REACTIVE_DISPOSED);
}
function disposeRootSelf(e = true) {
  disposeChildren(this, e);
  if (cleanupError && !globalQueue.Y) rethrowCleanupError();
}
function createOwner(e) {
  const n = context;
  const r = e?.transparent ?? false;
  const t = {
    id: inheritId(e, r, n),
    l: r ? CONFIG_TRANSPARENT : 0,
    // Present from birth: disposeChildren marks death here on roots too, and
    // a first store of a missing property is a shape transition plus a
    // properties-store allocation per root — on a 100×4 table teardown that
    // was 12 KB and most of disposal's time.
    R: REACTIVE_NONE,
    Qe: true,
    Ke: n?.Qe ? n.Ke : n,
    pe: null,
    Ge: null,
    Me: null,
    ke: null,
    A: n?.A || defaultContext,
    be: 0,
    T: null,
    _parent: n,
    dispose: disposeRootSelf
  };
  if (n) linkChild(n, t);
  return t;
}
function createRoot(e, n) {
  const r = createOwner(n);
  return runWithOwner(r, e, disposeRootSelf.bind(r, true));
}

// node_modules/@solidjs/signals/dist/prod/core/scheduler.js
var laneReadHook = null;
var laneStageHook = null;
var laneOutcomeHook = null;
var laneWriteHook = null;
var applyGuessesHook = null;
var laneSeamsHook = null;
var laneCorrectionsHook = null;
var endLanesHook = null;
var lanesBlockedHook = null;
var laneAdoptHook = null;
var laneServedHook = null;
var guessing = false;
var catchHook = null;
var freshHook = null;
var hiddenHook = null;
var boundarySeamHook = null;
var heldRunHook = null;
function installBoundaryHooks(e, o, n, t, l) {
  catchHook = e;
  freshHook = o;
  hiddenHook = n;
  boundarySeamHook = t;
  heldRunHook = l;
}
var swapHook = null;
var storeParkHook = null;
var storeCommitHook = null;
function installStoreHooks(e, o) {
  storeParkHook = e;
  storeCommitHook = o;
}
var releaseMarksHook = null;
var releaseAmbientMarksHook = null;
var observeFlightHook = null;
var holdWorkHook = null;
var stageMarkHook = null;
var keepReadersHook = null;
var attachHook = null;
var holdStagingHook = null;
var revertHook = null;
var passHook = null;
var wireExternalSourceHook = void 0;
var externalUntrackHook = void 0;
var transactions = [];
function newTransaction(e, o = null) {
  const n = {
    ln: [],
    rn: [[], []],
    fn: [],
    eo: null,
    _parent: o,
    P: e,
    Pe: null,
    tt: 0,
    nt: false,
    nn: null,
    Ue: false,
    un: false,
    I: null
  };
  if (!e) transactions.push(n);
  return n;
}
var passLane = null;
function setPassLane(e) {
  passLane = e;
}
var flushTransaction = null;
var passTx = null;
function joinPassTx(e, o) {
  if (globalQueue.Y && !o || flushTransaction !== null) return joinFuture(e);
  if (passTx === null) passTx = resolveTx(e);
  else merge(resolveTx(e), passTx);
  schedule();
}
function txOf(e) {
  return e.T.Re = resolveTx(e.T.Re);
}
function liveTx(e) {
  e = resolveTx(e);
  return transactions.indexOf(e) !== -1 ? e : null;
}
function resolveTx(e) {
  while (e.eo !== null) e = e.eo;
  return e;
}
function joinFuture(e) {
  if (laneStageHook && e?.P) return;
  const o = e && liveTx(e), n = flushTransaction;
  if (n === null) {
    if (e === null || o) flushTransaction = o || newTransaction(false);
  } else if (o) merge(o, n);
  if (!globalQueue.Y) schedule();
}
var adopted = [];
function merge(e, o) {
  e = resolveTx(e);
  o = resolveTx(o);
  if (e === o || e.P || o.P) return;
  if (observeFlightHook && adopter) adopted.push(e, o.nt);
  e.eo = o;
  o.tt += e.tt;
  o.nt ||= e.nt;
  append(o.ln, e.ln);
  append(o.rn[0], e.rn[0]);
  append(o.rn[1], e.rn[1]);
  append(o.fn, e.fn);
  if (e.I !== null) append(o.I ??= [], e.I);
  transactions.splice(transactions.indexOf(e), 1);
}
function blocked(e) {
  return e.tt !== 0 || blockedBy(e.ln, e) || !!lanesBlockedHook?.(e);
}
var judge = null;
function blockedBy(e, o, n) {
  for (let t = 0; t < e.length; t++) {
    const l = e[t];
    if (!(l.m & STATUS_PENDING) || l.R & REACTIVE_DISPOSED || l.l & CONFIG_GUESS || l.T.Re !== null && txOf(l) !== o || n && !n(l, o) || // A guess lane's member waiting on re-asks only (`reasks`) keeps what
    // it shows, and a `refresh()` holds nothing new (D-34 ¶3): it does not
    // keep the lane's other work off the screen (#4834: a memo over the
    // shown guess and a fresh answer stayed on its stale committed value).
    guessing && o.P && l.T.se && reasks(l)) continue;
    if (l.i === EFFECT_RENDER) {
      if (!(observeFlightHook && l.l & CONFIG_AHEAD && !o.P) && onScreen(l, judge ?? o)) return true;
      continue;
    }
    for (let e2 = l.o; e2 !== null; e2 = e2.t) {
      const n2 = e2.u;
      if ((n2.i === EFFECT_RENDER && n2.m & STATUS_PENDING && !(observeFlightHook && n2.l & CONFIG_AHEAD && !o.P) || n2.R & REACTIVE_FRAME_READ || n2.l & CONFIG_REDERIVE && n2.m === STATUS_PENDING) && (e2.Ne === n2.de || n2.T?.U != null) && !(n2.R & REACTIVE_DISPOSED) && onScreen(n2, judge ?? o)) return true;
    }
  }
  return false;
}
function onScreen(e, o) {
  return !hiddenHook?.(e) && !(e.R & REACTIVE_ZOMBIE && removalStagedBy(e, o));
}
function removalStagedBy(e, o) {
  while (e?.R & REACTIVE_ZOMBIE) e = e._parent;
  return e?.l & CONFIG_HELD && e.T?.Re != null && txOf(e) === resolveTx(o);
}
var heldTrims = [];
function heldTrim(e) {
  heldTrims.push(e);
}
var deferredZombies = [];
function deferZombie(e) {
  deleteFromHeap(e, dirtyQueue);
  e.R &= -4;
  deferredZombies.push(e);
}
function holdNode(e, o) {
  e.l |= CONFIG_HELD;
  list(e, o);
}
function list(e, o) {
  const n = ext(e);
  if (n.Re === o) return;
  n.Re = o;
  o.ln.push(e);
}
function holdFrame(e, o) {
  for (let n = e.pe; n !== null; n = n.Ge) {
    if (n.T?.Re?.P) continue;
    if (n.X !== void 0) {
      if (!(n.l & CONFIG_HELD)) holdNode(n, o);
      n.l |= CONFIG_HELD_FRAME;
    }
    holdFrame(n, o);
  }
}
function heldUnder(e, o, n) {
  for (let t = e.pe; t !== null; t = t.Ge) {
    if ((t.l & (CONFIG_HELD | CONFIG_OVERRIDE)) === CONFIG_HELD && txOf(t) !== o) n(t);
    heldUnder(t, o, n);
  }
}
function unhold(e) {
  e.T.Re = null;
  e.l &= ~CONFIG_HELD;
}
var dirtyQueue = {
  et: new Array(2e3).fill(void 0),
  p: false,
  Fe: 0,
  Et: 0
};
var clock = 0;
var scheduled = false;
var halted = false;
var haltNotified = false;
var syncDepth = 0;
var actionDepth = 0;
var question = 0;
function setQuestion(e) {
  question = e;
}
var MAINLINE_QUESTION = 2147483647;
function schedule() {
  if (halted) {
    notifyHalted();
    return;
  }
  if (scheduled) return;
  scheduled = true;
  if (!syncDepth && !globalQueue.Y) {
    queueMicrotask(flush);
  }
}
var ROOT_ERROR_HOOK = /* @__PURE__ */ Symbol.for("solid-js/root-error-hook");
var HALTED = "[REACTIVITY_HALTED]";
function haltReactivity(e) {
  if (halted) return;
  halted = true;
  rethrowCleanupError(true);
  let o = HALTED;
  const n = e !== void 0 && globalThis.reportError;
  n || e === void 0 ? console.error(o) : console.error(o, e);
  n && n(e);
}
function notifyHalted() {
  if (haltNotified) return;
  haltNotified = true;
  console.error(HALTED);
}
var GlobalQueue = class _GlobalQueue {
  rn = [[], []];
  Y = false;
  flush() {
    if (this.Y) return;
    this.Y = true;
    resyncUnflushedCompanions();
    passLane = null;
    passTx = null;
    try {
      sweepDormant();
      if (revertHook) revertHook();
      runHeap(dirtyQueue, _GlobalQueue._e);
      this.settle();
      clock++;
      if (false) ;
      scheduled = dirtyQueue.Et >= dirtyQueue.Fe || pendingNodes.length !== 0;
      this.run(EFFECT_RENDER);
      this.run(EFFECT_USER);
      if (false) ;
      if (false) ;
      if (false) ;
    } finally {
      this.Y = false;
      passTx = null;
    }
  }
  /** L2 — the seam: end of the pure phase. Commit this flush's staged nodes,
   * or park them with the transaction the flush joined; then land every
   * transaction no frame is waiting on. The landing flush is an ordinary
   * flush: the settle walk (async.ts) re-ran the parked readers in its pure
   * phase, and here no flight the transaction holds has a frame deriving
   * from it (`blocked`). */
  settle() {
    if (laneCorrectionsHook?.()) runHeap(dirtyQueue, _GlobalQueue._e);
    const e = flushTransaction;
    flushTransaction = null;
    applyGuessesHook?.(e);
    const o = e !== null && !e.P ? resolveTx(e) : null;
    if (o !== null) {
      const e2 = pendingNodes.length;
      for (let n3 = 0; n3 < e2; n3++) {
        const e3 = pendingNodes[n3];
        if (!(e3.l & (CONFIG_HELD | CONFIG_OVERRIDE)) && (e3.T === null || e3.T.Re === null || !e3.T.Re.P)) {
          if (e3.ue === NOT_PENDING && e3.m & STATUS_UNINITIALIZED && e3.i !== EFFECT_RENDER) continue;
          if (e3.ue !== NOT_PENDING && !(e3.m & (STATUS_PENDING | STATUS_UNINITIALIZED)) && e3.T?.me == null && e3.T?.Le == null && // A recovery to the last good value is a change of answer
          // (D-41): the error it replaces stays the display until it
          // commits, so it is held, not netted.
          !e3.T?.Te && // The comparator last: a pass that created children (an object
          // owning a fresh async memo, #4111) must not have it read them.
          // A NotReady read there is a change (`isSame`).
          isSame(e3, e3.le, e3.ue)) {
            e3.ue = NOT_PENDING;
            e3.l &= ~CONFIG_STAGED;
            continue;
          }
          holdNode(e3, o);
        }
        if (e3.l & CONFIG_STAGED) holdFrame(e3, o);
      }
      pendingNodes.length = 0;
      storeParkHook?.(o);
      const n2 = deferredZombies.splice(0);
      if (observeFlightHook) {
        n2.sort((e3, o2) => e3.he - o2.he);
        for (const e3 of n2) {
          const o2 = e3.o;
          if ((e3.R & (REACTIVE_DISPOSED | REACTIVE_ZOMBIE)) === REACTIVE_ZOMBIE && e3.l & CONFIG_VERDICT && !(o2 && o2.u === e3._parent && !o2.t)) recompute(e3);
        }
      }
    } else {
      commitPendingNodes();
      for (let e2 = 0; e2 < heldTrims.length; e2++) {
        const o2 = heldTrims[e2];
        if (o2.T?.U == null && !o2.Ae) trimStaleDeps(o2);
      }
    }
    if (heldTrims.length) heldTrims.length = 0;
    const n = this.rn;
    let t = null;
    if (laneSeamsHook) {
      this.rn = t = [[], []];
      laneSeamsHook(o);
      if (stagedReaders.length) stagedReaders.length = 0;
    }
    this.rn = [[], []];
    for (let e2 = transactions.length - 1; e2 >= 0; e2--) {
      const o2 = transactions[e2];
      if (blocked(o2)) continue;
      if (flushTransaction && resolveTx(flushTransaction) === o2) flushTransaction = null;
      transactions.splice(e2, 1);
      endLanesHook?.(o2);
      land(o2);
      e2 = transactions.length;
    }
    storeCommitHook?.();
    const l = o && liveTx(o);
    releaseAmbientMarksHook?.(l);
    const s = l !== null;
    for (let e2 = 0; e2 < 2; e2++) {
      if (s) append(l.rn[e2], n[e2]);
      this.rn[e2] = s || t?.[e2].length || this.rn[e2].length ? (t ? t[e2] : []).concat(s ? [] : n[e2], this.rn[e2]) : n[e2];
    }
    if (deferredZombies.length !== 0) {
      const e2 = deferredZombies.splice(0).sort((e3, o2) => e3.he - o2.he);
      for (let o2 = 0; o2 < e2.length; o2++) {
        if (!(e2[o2].R & REACTIVE_DISPOSED)) recompute(e2[o2]);
      }
    }
    boundarySeamHook?.();
  }
  run(e) {
    const o = this.rn[e - 1];
    if (o.length) {
      this.rn[e - 1] = [];
      runQueue(o, e);
    }
  }
  enqueue(e, o, n = passLane) {
    if (e) (n?.P ? n : this).rn[e - 1].push(o);
    schedule();
  }
  /** Status reaching the root: pending is absorbed (the root mount defers —
   * dev records it for the ASYNC_OUTSIDE_LOADING_BOUNDARY FYI); an error is
   * unhandled (`false` → the caller halts).
   *
   * L2: this is where a transaction is registered. Pending that reaches an
   * observer (a render effect: the frame) is a frame that cannot show — the
   * flush parks, and the transaction waits on the flight while a frame
   * derives from it (`blocked`). Pending nobody observes holds nothing: a
   * memo in flight that no frame reads is not a frame waiting. (Base: the
   * queue's `_asyncReporters`, INV-3's one registration site.)
   *
   * A boundary between the observer and the root (boundaries.ts) is asked
   * first: a fallback catches what is not ready under it, and the root
   * never hears of it. */
  notify(e, o, n, t) {
    if (catchHook?.(e, n & o, t)) return true;
    if (o & STATUS_PENDING) {
      if (n & STATUS_PENDING) {
        if (passLane === null) joinFuture(null);
      }
      return true;
    }
    return false;
  }
};
function reruns(e) {
  let o;
  for (let n = 0; n < e.fn.length; n++) {
    const t = e.fn[n];
    const l = t.T?.U?.source;
    if (t.R & REACTIVE_DISPOSED || t.m & STATUS_ERROR && (t.i || !(t.l & CONFIG_FRAME)) && l !== t && (l?.m ?? STATUS_ERROR) & STATUS_ERROR) continue;
    if (t.R & REACTIVE_FRAME_READ || observeFlightHook && t.l & CONFIG_VERDICT) {
      o = 1;
      if (!e.P) t.R &= ~REACTIVE_FRAME_READ;
      t.Ae = false;
      for (let e2 = t.pe; e2 !== null; e2 = e2.Ge) if (e2.i) e2.Ae = false;
      laneAdoptHook?.(t);
      enqueueSub(t);
    }
  }
  e.fn.length = 0;
  return o;
}
function land(e) {
  const o = reruns(e);
  if (releaseMarksHook && e.I !== null) releaseMarksHook(e.I);
  for (let o2 = 0; o2 < e.ln.length; o2++) {
    const n = e.ln[o2];
    if (n.T.Re === null || txOf(n) !== e) continue;
    n.T.Re = null;
    commitPendingNode(n);
  }
  if (o) globalQueue.rn[1].push(() => releaseQueues(e));
  else releaseQueues(e);
}
function releaseQueues(e) {
  for (let o = 0; o < 2; o++) {
    append(globalQueue.rn[o], e.rn[o]);
    e.rn[o] = [];
  }
}
function append(e, o) {
  for (let n = 0; n < o.length; n++) e.push(o[n]);
}
var pendingNodes = [];
var heldRewrites = [];
var stagedReaders = [];
function staleReader(e, o) {
  o.fn.push(e);
  e.R |= REACTIVE_FRAME_READ;
}
function queuePendingNode(e) {
  pendingNodes.push(e);
  if (!globalQueue.Y) markUnflushedStaged();
}
var notifyEpoch = 0;
function bumpNotifyEpoch() {
  notifyEpoch++;
}
function insertSubs(e) {
  e.we = notifyEpoch;
  const o = e.l;
  const n = (o & CONFIG_HAS_SNAPSHOT) !== 0 && e.T?.De !== void 0;
  for (let o2 = e.o; o2 !== null; o2 = o2.t) {
    const t = o2.u;
    if (t.R & REACTIVE_RECOMPUTING_DEPS && o2.Ne === t.de && (o2 !== t._ || !e.X)) t.R |= REACTIVE_MISSED_WAKE;
    if (n && t.l & CONFIG_IN_SNAPSHOT_SCOPE) {
      t.R |= REACTIVE_SNAPSHOT_STALE;
      continue;
    }
    enqueueSub(t);
    if (t.R & REACTIVE_OWNER_READS) markNode(t._parent, REACTIVE_CHECK);
  }
}
function reasks(e, o = new NewSet()) {
  return [...e.T.se ?? [e]].every((n) => n === e ? n.T.Ve : o.has(n) || (o.add(n), reasks(n, o)));
}
function laneDirty(e, o) {
  insertSubs(e);
  for (let n = e.o; n !== null; n = n.t) {
    const t = n.u;
    let l = t.T?.Re, s = t.i === EFFECT_RENDER;
    if ((t.m & (STATUS_PENDING | STATUS_UNINITIALIZED)) === STATUS_PENDING && !(t.l & CONFIG_OVERRIDE) && (reasks(t) || !t.i && l && !l.P && resolveTx(l) === resolveTx(o._parent))) list(t, l = o);
    if (s && e.l & CONFIG_VERDICT) t.l |= CONFIG_VERDICT, t.R &= ~REACTIVE_LANE_DIRTY;
    if (l?.P ? sameLane(l, o) || t.R & REACTIVE_ZOMBIE : t.i) t.R |= REACTIVE_LANE_DIRTY;
  }
}
function queueEffectRun(e) {
  e.Ae = true;
  globalQueue.enqueue(e.i, e.W ??= GlobalQueue.q.bind(null, e));
}
function sameLane(e, o) {
  return e === o || e.nn !== null && e.nn === o.nn;
}
function applyStaged(e) {
  return e.ue !== NOT_PENDING && (e.le = e.ue, e.ue = NOT_PENDING);
}
function superseded(e) {
  return !(e.m & STATUS_UNINITIALIZED) && !!e.T?.Ee && !e.T.Ve && (e.ue = NOT_PENDING, true);
}
function commitPendingNode(e) {
  if (!e.X) {
    e.l &= -385;
    applyStaged(e);
    return;
  }
  const o = (e.m & STATUS_PENDING) !== 0 && (e.ue === NOT_PENDING || superseded(e));
  const n = e.l & CONFIG_STAGED_ERROR;
  if (!o && e.T) e.T.Te = null;
  e.l = o ? e.l & -1048833 | CONFIG_INPUTS_PUBLISHED : e.l & -3147137;
  if (n) {
    const o2 = e.ue;
    e.ue = NOT_PENDING;
    e.ie = clock + 1;
    notifyStatus(e, STATUS_ERROR, o2);
  } else if (applyStaged(e)) {
    e.m &= ~STATUS_UNINITIALIZED;
    if (e.T != null) e.T.Ve = false, e.T.je = NOT_PENDING;
    if (e.i && e.i !== EFFECT_TRACKED) queueEffectRun(e);
  }
  e.Ie = false;
  e.R &= ~REACTIVE_MANUAL_WRITE;
  if (e.T?.U == null) trimStaleDeps(e);
  if (!(e.m & STATUS_PENDING)) e.m &= ~STATUS_UNINITIALIZED;
  if (!o && e.T != null && (e.T.me !== null || e.T.Le !== null)) GlobalQueue.Ce(e, false, true);
}
function commitPendingNodes() {
  for (let e = 0; e < pendingNodes.length; e++) {
    const o = pendingNodes[e];
    if (!(o.l & (CONFIG_OVERRIDE | CONFIG_HELD))) commitPendingNode(o);
  }
  pendingNodes.length = 0;
}
var globalQueue = new GlobalQueue();
function flush(e) {
  if (actionDepth > 0) {
    return e ? e() : void 0;
  }
  if (e) {
    syncDepth++;
    try {
      return e();
    } finally {
      try {
        flush();
      } finally {
        syncDepth--;
      }
    }
  }
  if (globalQueue.Y) {
    return;
  }
  if (halted) return;
  while (scheduled) {
    globalQueue.flush();
  }
  rethrowCleanupError();
}
function runQueue(e, o) {
  for (let n = 0; n < e.length; n++) e[n](o);
}

// node_modules/@solidjs/signals/dist/prod/core/heap.js
function enqueueSub(e) {
  if (dirtyQueue.Fe > e.he) dirtyQueue.Fe = e.he;
  insertIntoHeap(e, dirtyQueue);
}
function actualInsertIntoHeap(e, t) {
  const E = (e._parent?.Qe ? e._parent.Ke?.he : e._parent?.he) ?? -1;
  if (E >= e.he) e.he = E + 1;
  const n = e.he;
  const I = t.et[n];
  if (I === void 0) t.et[n] = e;
  else {
    const t2 = I.We;
    t2.ve = e;
    e.We = t2;
    I.We = e;
  }
  if (n > t.Et) t.Et = n;
}
function insertIntoHeap(e, t) {
  let E = e.R;
  if (E & (REACTIVE_IN_HEAP | REACTIVE_RECOMPUTING_DEPS)) return;
  if (E & REACTIVE_CHECK) {
    e.R = E & -4 | REACTIVE_DIRTY | REACTIVE_IN_HEAP;
  } else {
    e.R = E | REACTIVE_IN_HEAP;
    if (t.p) markNode(e);
  }
  if (!(E & REACTIVE_IN_HEAP_HEIGHT)) actualInsertIntoHeap(e, t);
}
function insertIntoHeapHeight(e, t) {
  let E = e.R;
  if (E & (REACTIVE_IN_HEAP | REACTIVE_RECOMPUTING_DEPS | REACTIVE_IN_HEAP_HEIGHT)) return;
  e.R = E | REACTIVE_IN_HEAP_HEIGHT;
  actualInsertIntoHeap(e, t);
}
function deleteFromHeap(e, t) {
  const E = e.R;
  if (!(E & (REACTIVE_IN_HEAP | REACTIVE_IN_HEAP_HEIGHT))) return;
  e.R = E & -25;
  const n = e.he;
  if (e.We === e) t.et[n] = void 0;
  else {
    const E2 = e.ve;
    const I = t.et[n];
    const i = E2 ?? I;
    if (e === I) t.et[n] = E2;
    else e.We.ve = E2;
    i.We = e.We;
  }
  e.We = e;
  e.ve = void 0;
}
function markHeap(e) {
  if (e.p) return;
  e.p = true;
  for (let t = 0; t <= e.Et; t++) {
    for (let E = e.et[t]; E !== void 0; E = E.ve) {
      if (E.R & REACTIVE_IN_HEAP) markNode(E);
    }
  }
}
function markNode(e, t = REACTIVE_DIRTY) {
  const E = e.R;
  if ((E & (REACTIVE_CHECK | REACTIVE_DIRTY)) >= t) return;
  e.R = E & -4 | t;
  for (let t2 = e.o; t2 !== null; t2 = t2.t) {
    markNode(t2.u, REACTIVE_CHECK);
  }
}
function runHeap(e, t) {
  e.p = false;
  for (e.Fe = 0; e.Fe <= e.Et; e.Fe++) {
    let E = e.et[e.Fe];
    while (E !== void 0) {
      if (E.R & REACTIVE_IN_HEAP) t(E);
      else adjustHeight(E, e);
      E = e.et[e.Fe];
    }
  }
  e.Et = 0;
}
function adjustHeight(e, t) {
  deleteFromHeap(e, t);
  let E = e.he;
  for (let t2 = e.C; t2; t2 = t2.G) {
    const e2 = t2.S;
    if (e2.X && e2.he >= E) E = e2.he + 1;
  }
  if (e.he !== E) {
    e.he = E;
    liftOwned(e, E);
    for (let E2 = e.o; E2 !== null; E2 = E2.t) if (E2.u !== e._parent) insertIntoHeapHeight(E2.u, t);
  }
}
function liftOwned(e, t) {
  for (let E = e.pe; E; E = E.Ge) if (E.Qe) liftOwned(E, t);
  else if (E.he <= t) {
    const e2 = E.R & (REACTIVE_IN_HEAP | REACTIVE_IN_HEAP_HEIGHT);
    deleteFromHeap(E, dirtyQueue);
    E.he = t + 1;
    if (e2) (e2 & REACTIVE_IN_HEAP ? insertIntoHeap : insertIntoHeapHeight)(E, dirtyQueue);
    liftOwned(E, t + 1);
  }
}

// node_modules/@solidjs/signals/dist/prod/core/graph.js
var slotUnobservedHook;
function setSlotUnobserved(e) {
  slotUnobservedHook = e;
}
function unlinkSubs(e) {
  const n = e.S;
  const l = e.G;
  const o = e.t;
  const s = e.en;
  if (o !== null) o.en = s;
  else n.Ze = s;
  if (s !== null) s.t = o;
  else {
    n.o = o;
    if (o === null) {
      if (n.l & CONFIG_SLOT_NODE) slotUnobservedHook(n);
      else if (n.T?.Ye) runCleanup(n.T.Ye);
      n.X && n.l & CONFIG_AUTO_DISPOSE && !(n.R & REACTIVE_ZOMBIE) && !(n.m & STATUS_PENDING) && (deferredReleases ? deferredReleases.push(n) : unobserved(n));
    }
  }
  return l;
}
function trimStaleDeps(e) {
  const n = e._;
  let l = n !== null ? n.G : e.C;
  if (l !== null) {
    do {
      l = unlinkSubs(l);
    } while (l !== null);
    if (n !== null) n.G = null;
    else e.C = null;
  }
}
function clearDeps(e) {
  if (e.C) {
    e._ = null;
    trimStaleDeps(e);
  }
}
var deferredReleases = null;
var deferReleases = (e) => deferredReleases = e;
function unobserved(e) {
  deleteFromHeap(e, dirtyQueue);
  clearDeps(e);
  disposeChildren(e, true);
}
var dormantNodes = new NewSet();
function sweepDormant() {
  if (dormantNodes.size === 0) return;
  for (const e of dormantNodes) {
    if (!e.o && e.l & CONFIG_AUTO_DISPOSE && !(e.m & STATUS_PENDING) && !(e.R & (REACTIVE_DISPOSED | REACTIVE_ZOMBIE))) {
      unobserved(e);
    }
  }
  dormantNodes.clear();
}
function link(e, n) {
  const l = n._;
  if (l !== null && l.S === e) return;
  let o = null;
  const s = n.R & REACTIVE_RECOMPUTING_DEPS;
  if (s) {
    o = l !== null ? l.G : n.C;
    if (o !== null && o.S === e) {
      o.Ne = n.de;
      return n._ = o;
    }
  }
  const r = e.Ze;
  if (r !== null && r.u === n && (!s || r.Ne === n.de)) return;
  const t = n._ = e.Ze = {
    S: e,
    u: n,
    G: o,
    en: r,
    t: null,
    Ne: n.de
  };
  if (l !== null) l.G = t;
  else n.C = t;
  if (r !== null) r.t = t;
  else e.o = t;
  bumpNotifyEpoch();
}

// node_modules/@solidjs/signals/dist/prod/core/async.js
function addPendingSource(e, n) {
  if (e.T?.se?.has(n)) return false;
  (ext(e).se ??= new NewSet()).add(n);
  return true;
}
function removePendingSource(e, n) {
  const t = e.T?.se;
  if (!t?.delete(n)) return false;
  if (!t.size) e.T.se = void 0;
  return true;
}
function clearInFlight(e) {
  if (e.T !== null) e.T.Ee = null;
}
function clearPendingSources(e) {
  if (e.T !== null) e.T.se = void 0;
}
function retryReaches(e, n) {
  for (let t = e.C; t; t = t.G) {
    const e2 = t.S;
    if (!(e2.R & REACTIVE_DISPOSED) && (e2 === n ? e2.m & STATUS_PENDING : e2.T?.se?.has(n))) return true;
  }
  return false;
}
function parkLoadingWindow(e, n) {
  ext(e).fe = true;
  if (n.source) addPendingSource(e, n.source);
  if (!(e.m & STATUS_ERROR)) setPendingError(e, n.source, n);
}
function setPendingError(e, n, t) {
  if (!n) {
    if (e.T !== null) e.T.U = null;
    return;
  }
  const r = t instanceof NotReadyError && t.source === n ? t : e.T?.U;
  ext(e).U = r instanceof NotReadyError && r.source === n ? r : new NotReadyError(n);
}
function forEachDependent(e, n) {
  for (let t = e.o; t !== null; t = t.t) n(t.u, t);
}
function walkDependents(e, n) {
  const t = new NewSet();
  const visit = (e2) => {
    const r = t.has(e2);
    if (n(e2, r) !== false && !r) {
      t.add(e2);
      forEachDependent(e2, visit);
    }
  };
  forEachDependent(e, visit);
}
function releaseIfSettledUnobserved(e) {
  if (e.X && e.l & CONFIG_AUTO_DISPOSE && !e.o && !(e.R & REACTIVE_ZOMBIE) && !(e.m & STATUS_PENDING)) e.R & REACTIVE_IN_HEAP ? e.R |= REACTIVE_RELEASE_AFTER : unobserved(e);
}
function releaseSettledDependents(e) {
  let n;
  walkDependents(e, (e2, t) => {
    if (!t && !e2.o && e2.l & CONFIG_AUTO_DISPOSE) (n ??= []).push(e2);
  });
  if (n) for (const e2 of n) releaseIfSettledUnobserved(e2);
}
function stageError(e, n, t) {
  if (!(e.l & CONFIG_HELD || t && e.R & REACTIVE_STAGED_READ && globalQueue.Y && !e.rr) || passLane) return false;
  clearPendingSources(e);
  if (e.T) e.T.fe = false;
  if (!((e.m &= STATUS_ERROR | STATUS_UNINITIALIZED) & STATUS_ERROR)) setPendingError(e);
  e.ue = n instanceof StatusError ? n : new StatusError(e, n);
  e.l |= CONFIG_STAGED | CONFIG_STAGED_ERROR;
  settlePendingSource(e);
  schedule();
  return true;
}
function settleErroredDependents(e, n) {
  let t = false;
  walkDependents(e, (e2, r) => {
    if (!r && e2.T?.U === n) {
      enqueueSub(e2);
      t = true;
    }
  });
  if (t) schedule();
}
function settlePendingSource(e, n = e) {
  removePendingSource(e, n);
  let t = false;
  let r;
  walkDependents(e, (o, s) => {
    if (s || // Another dependency may still carry the source. Not marked visited: that
    // dependency may be a later branch of this walk.
    n !== e && retryReaches(o, n) || !removePendingSource(o, n))
      return holdWorkHook && (o.l & CONFIG_VERDICT ? enqueueSub(o) : stageMarkHook(o, e)), false;
    o.ie = clock;
    const i = o.T?.se?.values().next().value;
    const f = o.m & STATUS_ERROR;
    if (i) {
      if (!f) setPendingError(o, i);
    } else {
      o.m &= ~STATUS_PENDING;
      if (!f) setPendingError(o);
      if (o.l & CONFIG_HELD && !(n.m & STATUS_PENDING)) joinFuture(txOf(o));
      if (o.T?.fe) {
        enqueueSub(o);
        t = true;
      } else if (storeParkHook) o.rr?.st();
      if (o.T !== null) o.T.fe = false;
      if (!o.o && o.l & CONFIG_AUTO_DISPOSE) (r ??= []).push(o);
      stageMarkHook?.(o, e);
    }
  });
  if (r) for (const e2 of r) releaseIfSettledUnobserved(e2);
  if (t) schedule();
}
function isThenable(e) {
  return e != null && typeof e === "object" && typeof e.then === "function";
}
function releaseFlightTeardown(e) {
  const n = e.T?.Se;
  if (n != null) {
    e.T.Se = null;
    n();
  }
}
function landBySetter(e, n, t, r, o) {
  try {
    t(n);
  } catch (e2) {
    o(e2);
    return false;
  }
  if (!(e.l & CONFIG_HELD)) {
    e.T.Te = null;
    e.l &= ~CONFIG_INPUTS_PUBLISHED;
  }
  if (r) landStatus(e, true);
  return true;
}
function handleAsync(e, n, t, r) {
  let o = false;
  let s = false;
  if (typeof n === "object" && n !== null) {
    untrack(() => {
      o = n[Symbol.asyncIterator];
      s = !o && isThenable(n);
    });
  }
  if (!s && !o) {
    if (e.T !== null) {
      e.T.Ee = null;
      if (holdWorkHook) e.l &= ~CONFIG_ASYNC;
    }
    e.Ie = false;
    return n;
  }
  ext(e).Ee = n;
  if (holdWorkHook) e.l |= CONFIG_ASYNC;
  e.T.ce = question || MAINLINE_QUESTION;
  e.T.se = void 0;
  let i;
  const handleError = (t2) => {
    if (e.T?.Ee !== n) return;
    let o2 = t2 instanceof NotReadyError;
    if (o2 && e.Ie) {
      clearInFlight(e);
      parkLoadingWindow(e, t2);
      e.ie = clock;
      return;
    }
    if (o2 || !stageError(e, t2)) {
      notifyStatus(e, o2 ? STATUS_PENDING : STATUS_ERROR, t2);
      if (!o2) disposeChildren(e, false, true);
    }
    if (o2) settlePendingSource(e);
    e.ie = clock;
    if (!o2) releaseSettledDependents(e);
    r?.(t2, o2);
  };
  const asyncWrite = (r2, o2) => {
    if (e.T?.Ee !== n) return;
    if (e.R & REACTIVE_DIRTY && !(holdWorkHook && e.m & STATUS_UNINITIALIZED)) return;
    const s2 = holdWorkHook && pendingNodes.some((e2) => e2.ue !== NOT_PENDING);
    const i2 = e.m & STATUS_UNINITIALIZED;
    landStatus(e);
    if (t) {
      if (!t(r2, i2, handleError)) return;
    } else {
      setSignal(e, () => r2);
    }
    if (e.ue === NOT_PENDING) {
      e.Ie = false;
      trimStaleDeps(e);
    }
    settlePendingSource(e);
    schedule();
    if (o2 || !s2) flush();
    o2?.();
  };
  const settleAutodispose = () => {
    if (e.l & CONFIG_AUTO_DISPOSE && !e.o && !(e.m & STATUS_PENDING)) {
      unobserved(e);
      return true;
    }
    return false;
  };
  const consumeIterator = (t2, r2) => {
    const o2 = t2[Symbol.asyncIterator]();
    let s2 = false;
    let f2 = false;
    let u = !r2;
    const close = () => {
      if (f2) return;
      f2 = true;
      try {
        const e2 = o2.return?.();
        if (isThenable(e2)) e2.then(void 0, () => {
        });
      } catch {
      }
    };
    cleanup(close, r2);
    ext(e).Se = close;
    const iterateOrRelease = () => {
      try {
        if (!settleAutodispose()) iterate();
      } catch (e2) {
        handleError(e2);
      }
    };
    const iterate = () => {
      let t3, r3, l2 = false, a = false, S = true;
      const E = o2.next();
      const c = isThenable(E) ? E : {
        then: (e2) => void e2(E)
      };
      c.then((r4) => {
        if (S && u) {
          t3 = r4;
          l2 = true;
          if (r4.done) f2 = true;
        } else if (e.T?.Ee !== n) {
          return;
        } else if (!r4.done) {
          s2 = true;
          asyncWrite(r4.value, iterateOrRelease);
        } else {
          f2 = true;
          if (s2) {
            schedule();
            flush();
          } else {
            asyncWrite(void 0);
          }
          settleAutodispose();
        }
      }, (t4) => {
        if (S && u) {
          r3 = t4;
          a = true;
        } else if (e.T?.Ee === n) {
          f2 = true;
          handleError(t4);
          settleAutodispose();
        }
      });
      S = false;
      if (a) {
        f2 = true;
        handleError(r3);
        if (u) throw r3;
        return true;
      }
      if (l2 && !t3.done) {
        i = t3.value;
        s2 = true;
        return iterate();
      }
      return l2 && t3.done;
    };
    const l = iterate();
    u = false;
    return s2 || l;
  };
  let f = null;
  const flattenIfIterable = (e2, n2) => {
    let t2 = false;
    if (typeof e2 === "object" && e2 !== null) {
      untrack(() => {
        t2 = e2[Symbol.asyncIterator];
      });
    }
    if (!t2) return false;
    i = void 0;
    const r2 = consumeIterator(e2, n2);
    if (!n2) f = r2;
    return true;
  };
  if (s) {
    let t2 = false, r2 = false, o2, s2 = true;
    n.then((r3) => {
      if (s2) {
        i = r3;
        t2 = true;
      } else {
        try {
          if (e.T?.Ee === n && !(e.R & REACTIVE_DISPOSED) && flattenIfIterable(r3, e)) return;
          asyncWrite(r3);
        } catch (e2) {
          handleError(e2);
        }
        settleAutodispose();
      }
    }, (e2) => {
      if (s2) {
        o2 = e2;
        r2 = true;
      } else {
        handleError(e2);
        settleAutodispose();
      }
    });
    s2 = false;
    if (r2) {
      handleError(o2);
      throw o2;
    } else if (!t2) {
      f = false;
    } else if (!flattenIfIterable(i)) {
      e.Ie = false;
    }
  }
  if (o) flattenIfIterable(n);
  if (f !== null) {
    if (!f) {
      if (e.Ie) return e.le;
      throw new NotReadyError(context);
    }
    e.Ie = false;
  }
  return i;
}
function clearStatus(e, n = false) {
  if (e.T?.se) clearPendingSources(e);
  if (e.T?.fe) e.T.fe = false;
  e.m = n ? 0 : e.m & STATUS_UNINITIALIZED;
  if (e.T?.U) setPendingError(e);
  const t = statusNotifierOf(e);
  if (t) t.call(e);
}
function landStatus(e, n = false) {
  const t = e.T?.se;
  if (t && (t.delete(e), t.size)) {
    e.T.fe = false;
    if (n) e.m = STATUS_PENDING;
    setPendingError(e, t.values().next().value);
  } else clearStatus(e, n);
}
function notifyStatus(e, n, t) {
  if (n === STATUS_ERROR && !(t instanceof StatusError) && !(t instanceof NotReadyError)) t = new StatusError(e, t);
  const r = n === STATUS_PENDING && t instanceof NotReadyError && t.source;
  if (r) {
    if (e.m & STATUS_ERROR) e.T.Te = e.T.U;
    addPendingSource(e, r);
  } else clearPendingSources(e);
  e.m = n | (n === STATUS_ERROR ? e.m & (STATUS_UNINITIALIZED | STATUS_NO_VALUE) ? STATUS_NO_VALUE : 0 : n === STATUS_PENDING && e.m & STATUS_NO_VALUE ? STATUS_UNINITIALIZED : e.m & STATUS_UNINITIALIZED);
  if (r) setPendingError(e, r, t);
  else ext(e).U = t;
  if (guessing && n === STATUS_PENDING && e.l & CONFIG_GUESS) {
    if (passLane === null) joinFuture(e.R & REACTIVE_REASK ? null : txOf(e)._parent);
    return;
  }
  const o = statusNotifierOf(e);
  if (o) {
    o.call(e);
    return;
  }
  propagateStatus(e, n, t);
}
function propagateStatus(e, n, t) {
  const r = n === STATUS_PENDING && t instanceof NotReadyError && t.source;
  forEachDependent(e, (o, s) => {
    o.ie = clock;
    if (o.l & CONFIG_REDERIVE || holdWorkHook && (o.l & CONFIG_VERDICT || r && o.l & CONFIG_STAGED_ERROR) && !(r && holdWorkHook(o, e)) || n === STATUS_PENDING && s.Ne !== o.de) {
      if (n !== STATUS_PENDING && removePendingSource(o, e)) settlePendingSource(o, e);
      enqueueSub(o);
      schedule();
      return;
    }
    if (r && o.T?.se?.has(r)) {
      if (passLane === null && (o.l & (CONFIG_HELD | CONFIG_OVERRIDE)) === CONFIG_HELD && globalQueue.Y && !freshHook?.(o, r.ie === clock)) joinFuture(txOf(o));
      return;
    }
    if (r || n !== STATUS_PENDING && (o.T?.U !== t || o.T?.se)) {
      if (laneStageHook && passLane !== null) laneStageHook(o, passLane, true, e);
      else {
        queuePendingNode(o);
        if (n === STATUS_PENDING && (o.l & (CONFIG_HELD | CONFIG_OVERRIDE)) === CONFIG_HELD && !o.i) if (guessing && o.m & STATUS_PENDING && reasks(o))
          unhold(o);
        else joinFuture(txOf(o));
      }
      notifyStatus(o, n, t);
      o.rr?.st(n, t);
    }
  });
}

// node_modules/@solidjs/signals/dist/prod/core/core.js
GlobalQueue._e = (e) => {
  if (e.i === EFFECT_TRACKED) {
    deleteFromHeap(e, dirtyQueue);
    e.Ae = true;
    globalQueue.enqueue(EFFECT_USER, e.Z);
  } else if (e.R & REACTIVE_ZOMBIE && !(e.R & REACTIVE_LANE_DIRTY)) deferZombie(e);
  else if (laneStageHook && e.R & REACTIVE_ZOMBIE && laneFrameMember(e)) {
    deleteFromHeap(e, dirtyQueue);
    e.R &= -65540;
  } else if (!(laneAdoptHook && e.T?.He && laneAdoptHook(e, 1))) recompute(e);
};
function laneFrameMember(e) {
  let t = e._parent;
  while (t.R & REACTIVE_ZOMBIE) t = t._parent;
  return (t.l & (CONFIG_OVERRIDE | CONFIG_GUESS)) === CONFIG_OVERRIDE || t.i && t.T?.Re?.P;
}
GlobalQueue.Ce = disposeChildren;
var tracking = false;
var context = null;
var snapshotCaptureActive = false;
var laneRoot;
var snapshotSources = null;
function ownerInSnapshotScope(e) {
  while (e) {
    if (e.Oe) return true;
    e = e._parent;
  }
  return false;
}
function recompute(e, t = false) {
  bumpNotifyEpoch();
  const n = e.i;
  let o;
  let E = NOT_PENDING;
  const s = passLane;
  const r = laneRoot;
  const l = laneStageHook && (laneRoot = t && (s || r));
  if (laneAdoptHook && !t && e.T) {
    const t2 = e.T.He;
    if (t2 ? t2 !== e.T.Ee && (e.T.He = void 0, 1) : e.l & CONFIG_OVERRIDE && !(e.R & REACTIVE_LANE_DIRTY)) laneAdoptHook(e, 2);
  }
  if (laneStageHook) {
    const n2 = t ? creatorPass(context) : null;
    const o2 = n2?.R | 0;
    if (o2 & REACTIVE_PROBED || n2 && (n2.l & CONFIG_MOUNT_AHEAD && n2.m & STATUS_UNINITIALIZED || n2.i === EFFECT_RENDER && n2._ && hasDep(n2, (e2) => e2.l & CONFIG_VERDICT, n2._))) e.l |= CONFIG_MOUNT_AHEAD;
    setPassLane((e.R & REACTIVE_LANE_DIRTY || (e.l & (CONFIG_OVERRIDE | CONFIG_GUESS)) === CONFIG_OVERRIDE) && e.T?.Re?.P ? e.T.Re : (
      // Loose `!=`: false with no creator lane (undefined == null).
      s?._parent.Pe != s && o2 & REACTIVE_RECOMPUTING_DEPS ? s : null
    ));
  }
  const a = e.l & CONFIG_STAGED_ERROR;
  let i;
  if (!t) {
    deleteFromHeap(e, dirtyQueue);
    if (laneStageHook && !n && (e.m & STATUS_PENDING || (e.l & (CONFIG_ASYNC | CONFIG_OWN_PROBE | CONFIG_HELD)) === (CONFIG_ASYNC | CONFIG_HELD))) e.l &= ~CONFIG_VERDICT;
    if (e.T !== null) {
      e.T.Ee = null;
      releaseFlightTeardown(e);
    }
    if (e.l & CONFIG_HELD) {
      const t2 = txOf(e);
      if (t2.P || e.l & CONFIG_LAGS) ;
      else if (!(e.l & (CONFIG_VERDICT | EFFECT_RENDER << 23)) || observeFlightHook && !(e.l & EFFECT_RENDER << 23) && bornInto(e, t2)) joinPassTx(t2, freshHook?.(e, e.m & STATUS_UNINITIALIZED));
      else if (t2 !== flushTransaction && !(e.m & STATUS_UNINITIALIZED || e.l & CONFIG_HELD_FRAME)) {
        if ((E = e.ue) !== NOT_PENDING) insertSubs(e);
        e.ue = NOT_PENDING;
        e.l &= ~CONFIG_HELD;
      }
    }
    if (n === EFFECT_TRACKED || e.l & CONFIG_STAGED) {
      const t2 = deferredReleases;
      deferReleases(o = []);
      disposeChildren(e);
      deferReleases(t2);
    } else if (e.pe !== null || e.ke !== null) parkChildren(e);
    if (passHook) {
      i = e.C !== null;
      if (e.T !== null && (e.l & CONFIG_STAGED_ERROR || e.T.Ft !== void 0)) passHook(e);
    }
    if (e.l & CONFIG_STAGED_ERROR) {
      e.ue = NOT_PENDING;
      e.l ^= CONFIG_STAGED_ERROR;
    }
  }
  const I = e.m & STATUS_UNINITIALIZED;
  const _ = e.m & STATUS_ERROR && e.T?.U;
  const N = (e.m & STATUS_PENDING) !== 0;
  const u = N && e.T?.se;
  const f = e.T?.se?.has(e);
  let T = false;
  let S = (e.R & REACTIVE_REASK) !== 0 && !(e.T !== null && !e.T.Ve && (e.m & STATUS_PENDING || e.ue !== NOT_PENDING && !e.T.Ht && !(e.R & REACTIVE_MANUAL_WRITE)));
  const A = context;
  context = e;
  e._ = null;
  e.de++;
  const c = e.R & REACTIVE_RELEASE_AFTER;
  e.R = REACTIVE_RECOMPUTING_DEPS | e.R & (REACTIVE_ZOMBIE | REACTIVE_REASK);
  e.ie = clock;
  let R = e.ue !== NOT_PENDING ? e.ue : e.le;
  let C = e.he;
  let O = false;
  let d = false;
  let D = tracking;
  tracking = true;
  try {
    if (e.l & CONFIG_SYNC) {
      R = e.X(R);
      if (e.T !== null) e.T.Ee = null;
      e.Ie = false;
    } else {
      const t2 = e.T?.Ee;
      const n2 = e.X(R);
      const o2 = typeof n2 === "object" && n2 !== null;
      const E2 = e.T?.Ee !== t2;
      if (false) ;
      R = E2 || !o2 ? n2 : handleAsync(e, n2);
      if (!E2 && !o2) {
        if (e.T !== null) {
          e.T.Ee = null;
          if (holdWorkHook) e.l &= ~CONFIG_ASYNC;
        }
        e.Ie = false;
      }
    }
    if ((e.m !== 0 || e.T !== null) && !(laneServedHook && e.m & STATUS_PENDING && laneServedHook(e, null, true))) clearStatus(e, t);
  } catch (t2) {
    const n2 = t2 instanceof NotReadyError;
    if (holdWorkHook && (!n2 || e.Ie)) e.l &= ~CONFIG_ASYNC;
    if (n2 && e.Ie) {
      parkLoadingWindow(e, t2);
    } else {
      if (n2 || !(T = stageError(e, t2, true))) {
        if (n2) ext(e).fe = true;
        notifyStatus(e, n2 ? STATUS_PENDING : STATUS_ERROR, t2);
        if (n2 && f && !e.T?.Ee) settlePendingSource(e);
      }
      if ((n2 || T) && u) {
        for (const t3 of u) if (t3 !== e && (t3.R & REACTIVE_DISPOSED || !(e.T?.se?.has(t3) && (t3.m & STATUS_PENDING || retryReaches(e, t3))))) settlePendingSource(e, t3);
      }
    }
  } finally {
    tracking = D;
    if (laneStageHook) laneRoot = r;
    O = (e.R & REACTIVE_MISSED_WAKE) !== 0;
    d = !!(e.R & (l ? s || n || !(e.m & STATUS_PENDING) ? REACTIVE_JOINED | REACTIVE_STAGED_READ : 0 : REACTIVE_JOINED));
    if (observeFlightHook) e.l = e.l & 1073709055 | e.R & REACTIVE_PROBED | (e.R & REACTIVE_WINDOW) << 9 | (e.R & REACTIVE_AHEAD) << 11;
    e.R = e.R & (REACTIVE_ZOMBIE | REACTIVE_DISPOSED | REACTIVE_FRAME_READ | REACTIVE_STAGED_READ | REACTIVE_LANE_READ | REACTIVE_SCREEN_READ | REACTIVE_PROBE_UNANSWERED) | (t ? e.R & REACTIVE_SNAPSHOT_STALE : 0);
    context = A;
    if (o) for (const e2 of o) releaseIfSettledUnobserved(e2);
    if (i && !S && e.m & STATUS_PENDING) S = !!passHook(e, 1);
    if (e.T !== null) e.T.Ve = S && (e.m & STATUS_PENDING) !== 0;
  }
  if (e.R & REACTIVE_DISPOSED) {
    clearDeps(e);
    clearInFlight(e);
    if (laneStageHook) setPassLane(s);
    return;
  }
  let p = !laneStageHook ? null : passLane;
  const G = !!e.T?.U || T;
  if (laneStageHook && p !== null) {
    if (laneStageHook(e, p, t, G)) setPassLane(p);
    else p = null;
  }
  if (!G) {
    const o2 = e.ue === NOT_PENDING;
    const E2 = !o2 ? e.ue : e.le;
    const s2 = flushTransaction ?? passTx;
    const r2 = o2 && I && !n || !!e.T?.Te || // In a flush that joined a hold, a recovery to the last good value is a
    // change of answer (D-41, S-53).
    !!(_ && s2) || !!a || // Lane work on a node a held pass created has no screen: its value is a
    // change (F-11, #3835).
    p !== null && e._parent?.l & CONFIG_HELD || !isSame(e, E2, R);
    if (n && r2 && // A stale lane reader that computed what it last applied owes no run.
    !(e.R & REACTIVE_SCREEN_READ && !e.Ae && Object.is(e.ge, R)) && // A re-staging pass owes no run: the commit replays the effect (#3802).
    o2) {
      e.Ae = !e.T?.U;
      if (!t) globalQueue.enqueue(n, e.W ??= GlobalQueue.q.bind(null, e), p);
    }
    if (laneOutcomeHook && !t && p === null && e.l & CONFIG_GUESS && laneOutcomeHook(e, R, G)) ;
    else if (G) ;
    else if (r2) {
      if (p !== null) {
        if (n && e.ue === NOT_PENDING) e.le = R;
        else e.ue = R;
        if (t && !n) e.m |= STATUS_UNINITIALIZED;
      } else if (t ? !(s2 !== null && (d || creatorPass(A)?.R & REACTIVE_JOINED)) : n && e.ue === NOT_PENDING) {
        e.le = R;
      } else {
        e.ue = R;
        if (_) e.T.Te = _;
        if (t) {
          holdNode(e, s2);
          e.m |= STATUS_UNINITIALIZED;
          freshHook?.(e, !l && flushTransaction);
        }
      }
      if (e.o !== null) p !== null ? laneDirty(e, p) : insertSubs(e);
    } else if (e.he != C) {
      for (let t2 = e.o; t2 !== null; t2 = t2.t) insertIntoHeapHeight(t2.u, dirtyQueue);
    }
    if (!r2 && !e.T?.U) {
      if (_) settleErroredDependents(e, _);
      if (u) {
        for (const t2 of u) if (t2 !== e) settlePendingSource(e, t2);
      }
    }
    if (f && !(e.m & (STATUS_PENDING | STATUS_UNINITIALIZED))) settlePendingSource(e);
  }
  if (t && p === null && d && e.m & STATUS_PENDING) {
    const t2 = flushTransaction ?? passTx;
    t2 && !t2.P && (n && freshHook?.(e) === CAUGHT_REARMED || holdNode(e, t2));
  }
  if (!e.T?.U && (p !== null || e.ue === NOT_PENDING) && !(n && e.Ae)) {
    if (t || n === EFFECT_TRACKED) trimStaleDeps(e);
    else heldTrim(e);
  }
  if (e.ue !== NOT_PENDING || e.T !== null && (e.T.me !== null || e.T.Le !== null) || (e.m & (STATUS_PENDING | STATUS_UNINITIALIZED)) !== 0 && (!t || (e.m & STATUS_PENDING) !== 0)) {
    e.l |= CONFIG_STAGED;
    if (p === null) queuePendingNode(e);
  }
  if (laneStageHook) setPassLane(s);
  if (O) {
    enqueueSub(e);
    schedule();
  }
  if (keepReadersHook && E !== NOT_PENDING && Object.is(R, E)) keepReadersHook(e);
  if (c) releaseIfSettledUnobserved(e);
}
function updateIfNecessary(e) {
  if (e.R & (REACTIVE_RECOMPUTING_DEPS | REACTIVE_DISPOSED)) return;
  if (e.R & REACTIVE_CHECK) {
    for (let t = e.C; t; t = t.G) {
      const n = t.S;
      if (n.X) {
        updateIfNecessary(n);
      }
      if (e.R & REACTIVE_DIRTY) {
        break;
      }
    }
  }
  if (e.R & REACTIVE_DIRTY || e.m & STATUS_PENDING && e.T?.U && e.ie < clock && !e.T?.Ee) {
    recompute(e);
  }
  e.R = e.R & (REACTIVE_SNAPSHOT_STALE | REACTIVE_IN_HEAP | REACTIVE_IN_HEAP_HEIGHT | REACTIVE_ZOMBIE | REACTIVE_DISPOSED | REACTIVE_MANUAL_WRITE | REACTIVE_FRAME_READ | REACTIVE_STAGED_READ | REACTIVE_LANE_READ | REACTIVE_SCREEN_READ | REACTIVE_PROBE_UNANSWERED);
}
function computed(e, t) {
  const n = t?.transparent ?? false;
  const o = t !== null && typeof t === "object" && "loadingValue" in t;
  const E = {
    id: inheritId(t, n, context),
    l: (n ? CONFIG_TRANSPARENT : 0) | (t?.ownedWrite ? CONFIG_OWNED_WRITE : 0) | (!context || t?.lazy ? CONFIG_AUTO_DISPOSE : 0) | (t?.sync ? CONFIG_SYNC : 0) | (t?.ae ? CONFIG_NO_SNAPSHOT : 0) | (t?.xe ?? 0) | (snapshotCaptureActive && ownerInSnapshotScope(context) ? CONFIG_IN_SNAPSHOT_SCOPE : 0),
    ye: t?.equals ?? isEqual,
    ke: null,
    A: context?.A ?? defaultContext,
    be: 0,
    X: e,
    le: o ? t.loadingValue : void 0,
    he: 0,
    ve: void 0,
    We: null,
    C: null,
    _: null,
    de: 0,
    o: null,
    Ze: null,
    _parent: context,
    Ge: null,
    Me: null,
    pe: null,
    R: t?.lazy ? REACTIVE_LAZY : REACTIVE_NONE,
    m: o ? 0 : STATUS_UNINITIALIZED,
    ie: clock,
    ue: NOT_PENDING,
    we: -1,
    Ie: o,
    // Cold fields live in `_x`: past ~39 in-object fields creation cost ~4x (§12).
    T: null
  };
  if (t?.unobserved) ext(E).Ye = t.unobserved;
  setupComputedNode(E, t);
  return E;
}
function ext(e) {
  return e.T ??= {
    Ee: null,
    Se: null,
    U: void 0,
    fe: void 0,
    se: void 0,
    Ye: void 0,
    De: void 0,
    me: null,
    Le: null,
    Re: null,
    Ve: false,
    je: NOT_PENDING,
    Be: -1,
    ce: 0,
    Ue: false,
    I: 0,
    Te: null
  };
}
var adopter = null;
function joinPass(e, t) {
  if (observeFlightHook && !flushTransaction) adopter = e, adopted.length = 0;
  e.R |= REACTIVE_JOINED;
  if (t.m & STATUS_UNINITIALIZED || e.i !== EFFECT_RENDER) joinPassTx(txOf(t), !e.i && e.m & STATUS_UNINITIALIZED || freshHook?.(e));
}
function frameRead(e, t) {
  const n = observeFlightHook && e.l & CONFIG_VERDICT;
  const o = laneStageHook && passLane !== null;
  if (laneStageHook && e.l & CONFIG_MOUNT_AHEAD && e.m & STATUS_UNINITIALIZED && (!o || t.m & STATUS_PENDING)) {
    joinPass(e, t);
    return false;
  }
  if (!(n && holdStagingHook(e, t)) && !((!o || e.m & STATUS_UNINITIALIZED && t.m & STATUS_PENDING) && !n && (!(e.l & EFFECT_RENDER << 23) || t.l & CONFIG_INPUTS_PUBLISHED))) {
    const E = txOf(t);
    if (o && passLane.over && resolveTx(passLane.over) === E && !n) return false;
    if (!(!o && E === flushTransaction && !n || bornInto(e, E))) {
      staleReader(e, E);
      if (o || n) laneServedHook(e, t);
      return true;
    }
  }
  joinPass(e, t);
  return false;
}
function bornInto(e, t) {
  return (e.m & STATUS_UNINITIALIZED || e.l & CONFIG_HELD_FRAME) && e.l & CONFIG_HELD && txOf(e) === t;
}
function hasDep(e, t, n) {
  for (let o = e.C; o !== null; o = o === n ? null : o.G) if (t(o.S)) return 1;
}
var fresh;
function readsFresh(e, t) {
  return t.ue !== NOT_PENDING && e.l & CONFIG_VERDICT && !hasDep(e, (e2) => e2 === t);
}
function creatorPass(e) {
  return e !== null && e.Qe ? e.Ke : e;
}
function parkChildren(e) {
  markDisposal(e);
  const t = ext(e);
  t.Le = e.ke;
  t.me = e.pe;
  e.ke = null;
  e.pe = null;
  e.be = 0;
}
function createEffectNode(e, t, n, o, E) {
  const s = E?.transparent ?? false;
  const r = {
    id: inheritId(E, s, context),
    l: (
      // CONFIG_FRAME for a render effect.
      o << 23 | (s ? CONFIG_TRANSPARENT : 0) | (E?.ownedWrite ? CONFIG_OWNED_WRITE : 0) | (E?.sync ? CONFIG_SYNC : 0) | (E?.xe ?? 0) | (snapshotCaptureActive && ownerInSnapshotScope(context) ? CONFIG_IN_SNAPSHOT_SCOPE : 0)
    ),
    ye: false,
    ke: null,
    A: context?.A ?? defaultContext,
    be: 0,
    X: e,
    le: void 0,
    he: 0,
    ve: void 0,
    We: null,
    C: null,
    _: null,
    de: 0,
    o: null,
    Ze: null,
    _parent: context,
    Ge: null,
    Me: null,
    pe: null,
    R: REACTIVE_LAZY,
    m: STATUS_UNINITIALIZED,
    ie: clock,
    ue: NOT_PENDING,
    we: -1,
    Ie: false,
    Ae: false,
    ge: void 0,
    qe: t,
    Je: n,
    ze: void 0,
    i: o,
    T: null
  };
  if (E?.unobserved) ext(r).Ye = E.unobserved;
  setupComputedNode(r, lazyOptions);
  return r;
}
var effectStatusNotify = null;
function setEffectStatusNotify(e) {
  effectStatusNotify = e;
}
function statusNotifierOf(e) {
  return e.i ? effectStatusNotify : null;
}
var lazyOptions = {
  lazy: true
};
function setupComputedNode(e, t) {
  e.We = e;
  const n = context?.Qe ? context.Ke : context;
  if (context) linkChild(context, e);
  if (n) e.he = n.he + 1;
  wireExternalSourceHook?.(e);
  !t?.lazy && recompute(e, true);
  if (snapshotCaptureActive && !t?.lazy) {
    if (!(e.m & STATUS_PENDING) && !(e.l & CONFIG_NO_SNAPSHOT)) takeSnapshot(e, e.le);
  }
}
function signal(e, t) {
  const n = {
    ye: t?.equals ?? isEqual,
    l: (t?.ownedWrite ? CONFIG_OWNED_WRITE : 0) | (t?.ae ? CONFIG_NO_SNAPSHOT : 0),
    le: e,
    o: null,
    Ze: null,
    ie: clock,
    ue: NOT_PENDING,
    // No `_time`/`_fn`/`_statusFlags`: stores make one signal per touched leaf,
    // so signal bytes are store bytes. Missing reads falsy on shared paths (§12e).
    we: -1,
    T: null
  };
  if (t?.unobserved) ext(n).Ye = t.unobserved;
  if (snapshotCaptureActive && !(n.l & CONFIG_NO_SNAPSHOT)) takeSnapshot(n, e);
  return n;
}
function isEqual(e, t) {
  return e === t;
}
function slotSignal(e, t, n, o, E) {
  const s = {
    ye: t,
    l: CONFIG_OWNED_WRITE | CONFIG_SLOT_NODE,
    le: e,
    o: null,
    Ze: null,
    ie: clock,
    ue: NOT_PENDING,
    we: -1,
    T: null,
    O: n,
    Xe: o,
    acc: E,
    px: void 0,
    pxv: void 0
  };
  return s;
}
var verdict = null;
function untrack(e, t) {
  const n = tracking;
  tracking = false;
  try {
    if (externalUntrackHook) return externalUntrackHook(e);
    return e();
  } finally {
    tracking = n;
  }
}
var refOwner = 0;
function runRefCallback(e) {
  const t = refOwner;
  refOwner = context;
  try {
    if (false) ;
    else untrack(e);
  } finally {
    refOwner = t;
  }
}
var spectating = false;
function prepareComputed(e, t) {
  if (e.R & REACTIVE_LAZY) {
    e.R &= ~REACTIVE_LAZY;
    recompute(e, true);
  } else if (e.R & REACTIVE_DISPOSED) {
    if (e.l & CONFIG_AUTO_DISPOSE) {
      const t2 = e._parent;
      if (t2 !== null) {
        if (t2.R & REACTIVE_DISPOSED) {
          e.l &= ~CONFIG_AUTO_DISPOSE;
          return;
        }
        if (!(e.R & REACTIVE_ZOMBIE)) linkChild(t2, e);
      }
      recompute(e, true);
    }
  } else ;
}
function readerSeesCommitted(e, t) {
  return !t || e.ue === NOT_PENDING || t.l & CONFIG_CHILDREN_FORBIDDEN;
}
var unflushedStaged = false;
function markUnflushedStaged() {
  unflushedStaged = true;
}
function unflushedValue(e) {
  if (globalQueue.Y || e.ue === NOT_PENDING || e.l & CONFIG_PROMOTED) return NOT_PENDING;
  if (e.l & CONFIG_HELD) return e.T.Be === clock ? e.T.je : NOT_PENDING;
  return e.le;
}
function stashFlushed(e) {
  const t = e.T;
  if (t.Be !== clock) {
    if (revertHook) heldRewrites.push(e);
    t.je = e.ue;
    t.Be = clock;
    unflushedStaged = true;
  }
}
var promotedWrites = [];
function markLateLinker(e) {
  e.R |= REACTIVE_MISSED_WAKE;
  return true;
}
function resyncUnflushedCompanions() {
  unflushedStaged = false;
  if (promotedWrites.length !== 0) {
    for (const e of promotedWrites) e.l &= ~CONFIG_PROMOTED;
    promotedWrites.length = 0;
  }
}
function pullComputed(e, t) {
  if (e.he >= dirtyQueue.Fe || e.R & REACTIVE_CHECK) {
    markNode(t);
    markHeap(dirtyQueue);
    updateIfNecessary(e);
  } else if (t.l & CONFIG_FRESH_READ) updateIfNecessary(e);
  const n = e.he;
  if (e._parent === t) e.R |= REACTIVE_OWNER_READS;
  else if (n >= t.he) liftOwned(t, t.he = n + 1);
}
function servesStaged(e, t, n) {
  return passLane === null && e.m & n.m & STATUS_UNINITIALIZED && t.ue !== NOT_PENDING && !(t.l & (CONFIG_HELD | CONFIG_STAGED_ERROR)) && !e.i && (e.R & REACTIVE_MISSED_WAKE || e.ue === NOT_PENDING && e.T?.$e !== clock && (!(e.m & STATUS_PENDING) || e.T?.se?.delete(n.T.U.source)) && (ext(e).$e = clock, e.R |= REACTIVE_MISSED_WAKE));
}
function read(e) {
  let t = context;
  if (t?.Qe) t = t.Ke;
  if (verdict !== null) {
    return verdict(e, t);
  }
  if (typeof e.X === "function") prepareComputed(e);
  if (!e.X && e.T?.De === void 0 && !snapshotCaptureActive && (!unflushedStaged || e.ue === NOT_PENDING) && // F-10, see readNodeFast
  !(e.l & CONFIG_OVERRIDE) && // lanes: the slow path's one arm
  true) {
    if (t) {
      if (laneStageHook) fresh = tracking && readsFresh(t, e);
      if (tracking) link(e, t);
      if (e.l & CONFIG_HELD && !(t.l & CONFIG_CHILDREN_FORBIDDEN)) {
        if (frameRead(t, e)) {
          return e.le;
        }
      }
    }
    if (!t || e.ue === NOT_PENDING || t.l & CONFIG_CHILDREN_FORBIDDEN) {
      return e.le;
    }
    const n2 = e.ue === e.le && Object.is(e.ue, e.le);
    if (n2 || (observeFlightHook && t.l & CONFIG_VERDICT || laneStageHook && passLane?.folded) && stagedScreen(t, e)) {
      return e.le;
    }
    stagedRead(t);
    return e.ue;
  }
  let n = false;
  let o;
  if (t) {
    if (laneStageHook) fresh = tracking && readsFresh(t, e);
    if (tracking) {
      o = link(e, t);
      if (e.X) {
        pullComputed(e, t);
        if (observeFlightHook && (t.m & STATUS_UNINITIALIZED ? t.l & CONFIG_HELD || flushTransaction : t.l & CONFIG_HELD_FRAME)) {
          if (t.i === EFFECT_RENDER && e.l & CONFIG_VERDICT && !(e.m & (STATUS_PENDING | STATUS_UNINITIALIZED))) t.R |= REACTIVE_AHEAD;
          if ((e.l & (CONFIG_VERDICT | CONFIG_FRAME | CONFIG_ASYNC | CONFIG_OWN_PROBE)) === CONFIG_VERDICT && !(t.l & CONFIG_ASYNC)) {
            const n2 = resolveTx(t.l & CONFIG_HELD ? txOf(t) : flushTransaction), o2 = ext(e);
            if (o2.Dt !== n2) {
              o2.Dt = n2;
              recompute(e);
            }
          }
        }
        if (observeFlightHook && !t.i) t.R |= e.l & CONFIG_VERDICT & (e.m & STATUS_PENDING && (t.l & CONFIG_STAGED || t.m & STATUS_UNINITIALIZED) ? t.l : -1);
      }
    }
    if (e.l & CONFIG_HELD && !(e.l & CONFIG_OVERRIDE) && !(t.l & CONFIG_CHILDREN_FORBIDDEN)) {
      if (e.m & STATUS_UNINITIALIZED) joinPass(t, e);
      else n = frameRead(t, e);
    }
  }
  if (laneReadHook && e.l & CONFIG_OVERRIDE) {
    const n2 = laneReadHook(t, e);
    if (n2 !== NOT_PENDING) return n2;
  }
  if (snapshotCaptureActive && t && t.l & CONFIG_IN_SNAPSHOT_SCOPE) {
    const n2 = e.T?.De;
    if (n2 !== void 0 && !(e.m & STATUS_ERROR)) {
      const o2 = n2 === NO_SNAPSHOT ? void 0 : n2;
      const E2 = e.ue !== NOT_PENDING ? e.ue : e.le;
      if (E2 !== o2 && (context !== refOwner || tracking)) t.R |= REACTIVE_SNAPSHOT_STALE;
      return o2;
    }
  }
  if (laneStageHook && e.m & STATUS_PENDING && !n && !(e.l & CONFIG_OVERRIDE) && !(e.m & STATUS_UNINITIALIZED)) {
    if (t !== null && t.l & CONFIG_VERDICT && !(t.l & CONFIG_MOUNT_AHEAD && t.m & STATUS_UNINITIALIZED)) n = observeFlightHook(t, e);
    else if (passLane !== null && (!(t?.m & STATUS_UNINITIALIZED) || bornOfLaneRerun(t)))
      n = laneServedHook(t, e, true);
  }
  if (e.m & STATUS_PENDING && !n) {
    if (t) {
      if (!(t.l & CONFIG_CHILDREN_FORBIDDEN || refOwner !== 0 && !tracking) || e.m & STATUS_UNINITIALIZED) {
        if (observeFlightHook && servesStaged(t, e, e)) {
          return e.ue;
        }
        if (!tracking && !spectating && e !== t) link(e, t);
        throw e.T?.U;
      }
    } else if (e.m & STATUS_UNINITIALIZED) {
      throw e.T?.U;
    }
  }
  if (e.X && e.m & STATUS_ERROR) {
    if (o && e.ie < clock && !(e.R & REACTIVE_ZOMBIE)) {
      recompute(e);
      return read(e);
    }
    if (!n && e.l & CONFIG_STAGED_ERROR) serve(e, t);
    throw e.T?.U;
  }
  if (n || !t) throwShown(e);
  const E = serve(e, n ? null : t);
  if (!t && typeof e.X === "function" && e.l & CONFIG_AUTO_DISPOSE && !(e.m & STATUS_PENDING) && !e.o) {
    dormantNodes.add(e);
    schedule();
  }
  return E;
}
function bornOfLaneRerun(e) {
  const t = e._parent;
  return passLane._parent?.Pe !== passLane && t?.X && !(t.m & STATUS_UNINITIALIZED | t.l & CONFIG_FRAME);
}
function throwShown(e) {
  if (e.T?.Te) {
    throw e.T.Te;
  }
}
function serve(e, t) {
  if (e.ue !== NOT_PENDING && e.m & STATUS_UNINITIALIZED && (!t || spectating || t.l & CONFIG_CHILDREN_FORBIDDEN)) {
    if (refOwner !== 0) {
      const t2 = creatorPass(context);
      if (t2 && e.l & CONFIG_HELD && bornInto(t2, txOf(e))) {
        return e.ue;
      }
    }
    throw new NotReadyError(null);
  }
  const n = t && unflushedStaged ? unflushedValue(e) : NOT_PENDING;
  if (n !== NOT_PENDING) {
    markLateLinker(t);
    return n;
  }
  if (readerSeesCommitted(e, t) || observeFlightHook && t.l & CONFIG_VERDICT && !(e.m & STATUS_UNINITIALIZED) && stagedScreen(t, e) && !throwShown(e)) {
    return e.le;
  }
  stagedRead(t, e);
  if (e.l & CONFIG_STAGED_ERROR) {
    throw e.ue;
  }
  return e.ue;
}
function stagedRead(e, t) {
  if (!(t?.m & STATUS_UNINITIALIZED)) {
    if (laneServedHook && passLane !== null) laneServedHook(e, null);
    e.R |= REACTIVE_STAGED_READ;
    if (laneSeamsHook && (passLane !== null || e.i && e.l & CONFIG_VERDICT)) stagedReaders.push(e);
  }
}
function stagedScreen(e, t) {
  if (flushTransaction === null || bornInto(e, flushTransaction) || (t?.l & (CONFIG_HELD | CONFIG_OVERRIDE)) === CONFIG_HELD || // This flush's own write read by a pass with an inherited posture is the
  // frame's derivation (D-25, #4544).
  observeFlightHook && holdStagingHook(e, t)) return false;
  if (laneStageHook && t && fresh && passLane && e.R >> WINDOW_KINDS != 1) passLane.Gt = 1;
  staleReader(e, flushTransaction);
  return true;
}
function notePromotedWrite(e) {
  if (globalQueue.Y || e.l & CONFIG_PROMOTED) return;
  e.l |= CONFIG_PROMOTED;
  promotedWrites.push(e);
}
function captureWriteSnapshot(e, t) {
  if (e.l & CONFIG_NO_SNAPSHOT || e.X !== void 0 || e.T?.De !== void 0) return;
  takeSnapshot(e, t);
}
function takeSnapshot(e, t) {
  ext(e).De = t === void 0 ? NO_SNAPSHOT : t;
  e.l |= CONFIG_HAS_SNAPSHOT;
  snapshotSources.add(e);
}
var writeHook = null;
function isSame(e, t, n) {
  if (e.ye === isEqual) return t === n;
  try {
    return e.ye && e.ye(t, n);
  } catch (t2) {
    if (!(t2 instanceof NotReadyError)) return notifyStatus(e, STATUS_ERROR, t2), true;
  }
}
function setSignal(e, t) {
  if (writeHook !== null) writeHook(e);
  const n = e.ue === NOT_PENDING ? e.le : e.ue;
  if (typeof t === "function") t = t(n);
  if (laneWriteHook && e.l & CONFIG_OVERRIDE) return laneWriteHook(e, t);
  if (e.l & CONFIG_HELD) joinFuture(txOf(e));
  const o = observeFlightHook ? e.ye !== isEqual : null;
  const E = !!(e.m & STATUS_UNINITIALIZED) || !!e.T?.Te || (o === false ? n !== t : !isSame(e, n, t));
  if (!E) return t;
  if (snapshotCaptureActive) captureWriteSnapshot(e, n);
  const s = e.ue !== NOT_PENDING;
  if (!s) queuePendingNode(e);
  else if (e.l & CONFIG_HELD && !globalQueue.Y) stashFlushed(e);
  e.ue = o && s && !(e.m & STATUS_UNINITIALIZED || e.T?.Te) && isSame(e, e.le, t) ? e.le : t;
  if (context !== null) notePromotedWrite(e);
  if (e.X !== void 0) e.ie = clock;
  if (s && e.we === notifyEpoch) return t;
  insertSubs(e);
  schedule();
  return t;
}
function setMemo(e, t) {
  const n = e.l & CONFIG_HELD && !(e.R & REACTIVE_MANUAL_WRITE) && txOf(e) !== flushTransaction;
  if (n && typeof t === "function") {
    const n2 = t(e.le);
    t = () => n2;
  }
  if (e.m & STATUS_ERROR) {
    e.T.Te = e.T.U;
    notifyStatus(e, STATUS_NONE);
  }
  t = setSignal(e, t);
  e.l &= ~CONFIG_STAGED_ERROR;
  if (n) {
    e.R = e.R & ~REACTIVE_CHECK | REACTIVE_DIRTY;
    insertIntoHeap(e, dirtyQueue);
    schedule();
  } else if (e.ue !== NOT_PENDING) e.R |= REACTIVE_MANUAL_WRITE;
  return t;
}
function runWithOwner(e, t, n) {
  const o = context;
  const E = tracking;
  context = e;
  tracking = false;
  try {
    return n === void 0 ? t() : t(n);
  } finally {
    context = o;
    tracking = E;
  }
}

// node_modules/@solidjs/signals/dist/prod/core/identities.js
var signalHook = null;

// node_modules/@solidjs/signals/dist/prod/core/effect.js
function effect(e, t, E, f) {
  const u = !!f?.user;
  const o = createEffectNode(e, t, E, u ? EFFECT_USER : EFFECT_RENDER, f);
  recompute(o, true);
  f?.defer ? applyStaged(o) : o.ue === NOT_PENDING && (o.T?.Re?.P || o.i === EFFECT_USER || f?.schedule ? globalQueue.enqueue(o.i, runEffect.bind(null, o), o.T?.Re) : (
    // Type 0: the synchronous first render, not a queued run (D-19).
    runEffect(o, 0)
  ));
}
function notifyEffectStatus() {
  const e = this.m;
  const t = this.T?.U;
  if (e & STATUS_ERROR) {
    globalQueue.notify(this, STATUS_PENDING, 0);
    if (this.i === EFFECT_USER) {
      if (this.m & STATUS_ERROR) queueEffectRun(this);
      return;
    }
    escalate(this, unwrapStatusError(t));
  } else if (
    // A user effect's run owed for a pass a new question has since made
    // pending is for a world that will not commit (F-1, F-2): void — the
    // effect re-runs when that question settles (`settlePendingSource`). A
    // quiet re-ask keeps it: the pass still answers the question asked (F-9).
    this.i === EFFECT_USER
  ) {
    if (e & STATUS_PENDING && this.Ae && !t?.source?.T?.Ve) ext(this).fe = !(this.Ae = false);
  } else if (this.i === EFFECT_RENDER) {
    globalQueue.notify(this, STATUS_PENDING | STATUS_ERROR, e, t);
  }
}
function escalate(e, t, E) {
  if (!globalQueue.notify(e, STATUS_ERROR, STATUS_ERROR)) {
    haltReactivity(t);
    throw t;
  }
}
function runEffect(e, t) {
  if (!e.Ae || e.R & REACTIVE_DISPOSED) return;
  if (t && heldRunHook?.(e)) return;
  if (t && attachHook?.(e)) return;
  if (e.m & STATUS_ERROR && e.i === EFFECT_USER) {
    const t2 = unwrapStatusError(e.T?.U);
    e.ge = e.le;
    e.Ae = false;
    try {
      e.Je ? e.Je(t2, () => {
        const t3 = e.ze;
        e.ze = void 0;
        t3?.();
      }) : console.error(t2);
    } catch (t3) {
      escalate(e, t3);
    }
    return;
  }
  const E = e.T?.U == null;
  const f = e.ze;
  e.ze = void 0;
  try {
    f?.();
    const t2 = e.qe(e.le, e.ge);
    if (false) ;
    e.ze = typeof t2 === "function" ? t2 : void 0;
  } catch (t2) {
    ext(e).U = new StatusError(e, t2);
    e.m |= STATUS_ERROR;
    escalate(e, t2);
  } finally {
    e.ge = e.le;
    e.Ae = false;
    if (E) trimStaleDeps(e);
  }
}
GlobalQueue.q = runEffect;
setEffectStatusNotify(notifyEffectStatus);

// node_modules/@solidjs/signals/dist/prod/core/error-hooks.js
var ambientHook;
var reported = /* @__PURE__ */ new WeakSet();
function hookFor(e) {
  for (let n = e; n; n = n._parent) {
    const e2 = n[ROOT_ERROR_HOOK];
    if (e2 !== void 0) return e2;
  }
  return ambientHook;
}
function labels(e) {
  const n = [];
  for (let o = e; o; o = o._parent) {
    const e2 = o._name;
    if (typeof e2 === "string" && e2.length) n.push(e2);
  }
  return n.length ? n.reverse() : void 0;
}
function reportClientError(e, n, o) {
  const r = e !== null && (typeof e === "object" || typeof e === "function");
  if (r) {
    if (reported.has(e)) return;
    reported.add(e);
  }
  const t = hookFor(n);
  if (t === void 0) return;
  const i = {};
  const f = labels(n);
  const c = labels(o) ?? f;
  if (c !== void 0) i.ownerPath = c;
  if (f !== void 0) i.boundaryPath = f;
  try {
    t(e, i);
  } catch (e2) {
    console.error(e2);
  }
}

// node_modules/@solidjs/signals/dist/prod/store/types.js
var $TRACK = /* @__PURE__ */ Symbol(0);
var $TARGET = /* @__PURE__ */ Symbol(0);
var $PROXY = /* @__PURE__ */ Symbol(0);
var $RECORD = /* @__PURE__ */ Symbol(0);
var rawValues = /* @__PURE__ */ new WeakSet();
var rawValuesUsed = false;
var $THIN = /* @__PURE__ */ Symbol(0);
var storeKeys = null;
function installStoreKeys(e) {
  storeKeys = e;
}
function isRawValue(e) {
  return rawValuesUsed && rawValues.has(e);
}
function markRaw(e) {
  if (typeof e === "function") {
    if (e.prototype) wrappableProtos.set(e.prototype, false);
  } else if (isWrappable(e)) {
    rawValuesUsed = true;
    rawValues.add(e);
  }
  return e;
}
function markRawOne(e) {
  if (isWrappable(e)) {
    if (e[$THIN] !== void 0) return;
    rawValuesUsed = true;
    rawValues.add(e);
  }
}
function markRawIngest(e) {
  if (Array.isArray(e)) {
    for (let r = 0, a = e.length; r < a; r++) markRawOne(e[r]);
  } else {
    for (const r in e) markRawOne(e[r]);
  }
}
var OBJECT_PROTO = Object.prototype;
var wrappableProtos = /* @__PURE__ */ new WeakMap();
function isWrappable(e) {
  if (e == null || typeof e !== "object") return false;
  const r = Object.getPrototypeOf(e);
  if (r === OBJECT_PROTO || r === null) return true;
  if (Array.isArray(e)) return true;
  let a = wrappableProtos.get(r);
  if (a === void 0) {
    a = Object.prototype.toString.call(e) === "[object Object]" && (typeof Node === "undefined" || !(e instanceof Node)) && isWrappable(r);
    wrappableProtos.set(r, a);
  }
  return a;
}
function ownEnumerableKeys(e) {
  return Reflect.ownKeys(e).filter((r) => Object.prototype.propertyIsEnumerable.call(e, r));
}
var writeOverride = false;
function setWriteOverride(e) {
  writeOverride = e;
}

// node_modules/@solidjs/signals/dist/prod/store/thinParents.js
var thinParents = /* @__PURE__ */ new WeakMap();

// node_modules/@solidjs/signals/dist/prod/signals.js
function onCleanup(e) {
  return cleanup(e);
}
function accessor(e) {
  const t = read.bind(null, e);
  t[$REFRESH] = e;
  return t;
}
function createSignal(e, t) {
  if (typeof e === "function") {
    const r2 = computed(e, t);
    r2.l &= ~CONFIG_AUTO_DISPOSE;
    return [accessor(r2), setMemo.bind(null, r2)];
  }
  const r = signal(e, t);
  if (signalHook !== null) signalHook(r);
  return [accessor(r), setSignal.bind(null, r)];
}
function createMemo(e, t) {
  return accessor(computed(e, t));
}
function createEffect(e, t, r) {
  effect(e, t.effect || t, t.error, {
    user: true,
    ...r
  });
}
function createRenderEffect(e, t, r) {
  effect(e, t, void 0, r);
}

// node_modules/@solidjs/signals/dist/prod/map.js
function mapArray(t, e, i) {
  const s = typeof i?.keyed === "function" ? i.keyed : void 0;
  const n = e.length > 1;
  const r = e;
  const o = {
    H: createOwner(),
    it: 0,
    st: t,
    ot: [],
    ft: r,
    ht: [],
    ln: [],
    Xe: s,
    ct: s || i?.keyed === false ? [] : void 0,
    lt: n && i?.keyed !== false ? [] : void 0,
    ut: i?.keyed === false,
    L: i?.fallback
  };
  const h = computed(updateKeyedMap.bind(o), void 0);
  h.l &= ~CONFIG_AUTO_DISPOSE;
  return accessor(h);
}
var pureOptions = {
  ownedWrite: true
};
function trySmallMove(t, e, i, s) {
  const n = t.ot;
  const r = t.it - 1;
  const o = [];
  const h = [];
  const f = [];
  let c = 256;
  let a = s;
  let u = s;
  while (a <= r && u <= i - 1) {
    const t2 = n[a];
    const s2 = e[u];
    if (t2 === s2) {
      const t3 = a;
      do {
        u++;
      } while (++a <= r && u < i && n[a] === e[u]);
      f.push(t3, u - a + t3, a - t3);
      continue;
    }
    let l = -1;
    let w = Math.min(32 - o.length, r - a, c);
    for (let t3 = 1; t3 <= w; t3++) {
      if (n[a + t3] === s2) {
        l = t3;
        break;
      }
    }
    c -= l === -1 ? w : l;
    let d = -1;
    w = Math.min(32 - h.length, i - 1 - u, c);
    for (let i2 = 1; i2 <= w; i2++) {
      if (e[u + i2] === t2) {
        d = i2;
        break;
      }
    }
    c -= d === -1 ? w : d;
    if (l !== -1 && (d === -1 || l <= d)) {
      while (l-- > 0) o.push(a++);
      continue;
    }
    if (d !== -1) {
      while (d-- > 0) h.push(u++);
      continue;
    }
    if (c <= 0 || o.length === 32 || h.length === 32) return false;
    o.push(a++);
    h.push(u++);
  }
  for (; a <= r; a++) {
    if (o.length === 32) return false;
    o.push(a);
  }
  for (; u <= i - 1; u++) {
    if (h.length === 32) return false;
    h.push(u);
  }
  return commitSmallMove(t, e, i, s, o, h, f);
}
function commitSmallMove(t, e, i, s, n, r, o) {
  const h = t.ot;
  let f;
  let c;
  let a;
  if (r.length !== 0) {
    a = new Array(n.length);
    for (c = 0; c < r.length; c++) {
      let t2 = -1;
      for (f = 0; f < n.length; f++) {
        if (!a[f] && h[n[f]] === e[r[c]]) {
          t2 = f;
          break;
        }
      }
      if (t2 === -1) return false;
      a[t2] = true;
      r[c] = r[c] << 6 | t2;
    }
  }
  for (f = 0; f < n.length; f++) {
    const t2 = h[n[f]];
    if (t2 === void 0) return false;
    for (c = s - 1; (c = h.indexOf(t2, c + 1)) !== -1; ) if (!n.includes(c)) return false;
  }
  const u = t.ht;
  const l = t.ln;
  const w = u.slice(0, i);
  const d = l.slice(0, i);
  for (let t2 = 0; t2 < o.length; t2 += 3) {
    const e2 = o[t2];
    const i2 = o[t2 + 1];
    if (e2 !== i2) {
      for (let s2 = 0; s2 < o[t2 + 2]; s2++) {
        w[i2 + s2] = u[e2 + s2];
        d[i2 + s2] = l[e2 + s2];
      }
    }
  }
  for (c = 0; c < r.length; c++) {
    const t2 = r[c] >> 6;
    const e2 = n[r[c] & 63];
    w[t2] = u[e2];
    d[t2] = l[e2];
  }
  t.ht = w;
  t.ln = d;
  t.it = i;
  t.ot = e;
  for (f = 0; f < n.length; f++) {
    if (a === void 0 || !a[f]) l[n[f]].dispose();
  }
  return true;
}
function stageRemoval(t, e, i, s, n, r, o, h, f) {
  const c = t.Xe;
  const a = t.ot;
  const u = t.ln;
  const l = [];
  let w = i;
  for (let d = i; d <= n; w++, d++) {
    const n2 = c ? c(e[d]) : e[d];
    while (w <= s && (c ? c(a[w]) : a[w]) !== n2) l.push(u[w++]);
    if (w > s) {
      o.fill(void 0);
      return null;
    }
    r[d] = t.ht[w];
    o[d - i] = u[w];
    if (h) h[d - i] = t.ct[w];
    if (f) f[d - i] = t.lt[w];
  }
  for (; w <= s; w++) l.push(u[w]);
  return l;
}
function commitWindow(t, e, i, s, n, r, o, h, f) {
  const c = t.ln;
  const a = t.ct;
  const u = t.lt;
  const l = t.it;
  const w = i - l;
  let d, p;
  if (w > 0) {
    c.length = i;
    if (a) a.length = i;
    if (u) u.length = i;
    for (d = l - 1, p = i - 1; d > n; d--, p--) {
      c[p] = c[d];
      if (a) a[p] = a[d];
      if (u) u[p] = u[d];
    }
  } else if (w < 0) {
    for (d = n + 1, p = r + 1; d < l; d++, p++) {
      c[p] = c[d];
      if (a) a[p] = a[d];
      if (u) u[p] = u[d];
    }
    c.length = i;
    if (a) a.length = i;
    if (u) u.length = i;
  }
  for (p = s; p <= r; p++) {
    c[p] = o[p - s];
    if (a) writeRow(a[p] = h[p - s], e[p]);
    if (u) setSignal(u[p] = f[p - s], p);
  }
  for (p = r + 1; p < i; p++) {
    if (a) writeRow(a[p], e[p]);
    if (u && w !== 0) setSignal(u[p], p);
  }
}
var writeRow = (t, e) => t.le === e && t.ue === NOT_PENDING || setSignal(t, e);
function updateKeyedMap() {
  this.H.Ke = getOwner();
  let t = this.st() || [];
  t[$TRACK];
  const e = t.length;
  runWithOwner(this.H, updateKeyedRows.bind(this, t, e));
  return this.ht;
}
function updateKeyedRows(t, e) {
  const i = t.slice(0);
  let s, n, r, o, h, f = this.ct ? this.ut ? () => {
    o[r] = signal(i[n], pureOptions);
    return this.ft(accessor(o[r]), n);
  } : () => {
    o[r] = signal(i[n], pureOptions);
    h && (h[r] = signal(n, pureOptions));
    return this.ft(accessor(o[r]), h ? accessor(h[r]) : void 0);
  } : this.lt ? () => {
    const t2 = i[n];
    h[r] = signal(n, pureOptions);
    return this.ft(t2, accessor(h[r]));
  } : () => {
    const t2 = i[n];
    return this.ft(t2);
  };
  if (e === 0) {
    if (this.it !== 0) {
      this.H.dispose(false);
      this.ln = [];
      this.ot = [];
      this.ht = [];
      this.it = 0;
      this.ct && (this.ct = []);
      this.lt && (this.lt = []);
    }
    if (this.L && !this.ht.length) {
      this.ln[0]?.dispose();
      this.ht[0] = runWithOwner(this.ln[0] = createOwner(), this.L);
    }
  } else if (this.it === 0) {
    const t2 = new Array(e);
    const c = new Array(e);
    o = this.ct && new Array(e);
    h = this.lt && new Array(e);
    try {
      for (n = 0; n < e; n++) {
        r = n;
        t2[n] = runWithOwner(c[n] = createOwner(), f);
      }
    } catch (t3) {
      for (s = 0; s <= n; s++) c[s]?.dispose();
      throw t3;
    }
    if (this.ln[0]) this.ln[0].dispose();
    this.ht = t2;
    this.ln = c;
    o && (this.ct = o);
    h && (this.lt = h);
    this.ot = i;
    this.it = e;
  } else {
    let t2, c, a, u, l, w, d, p, m, O;
    for (t2 = 0, c = Math.min(this.it, e); t2 < c && (this.ot[t2] === i[t2] || this.ct && compare(this.Xe, this.ot[t2], i[t2])); t2++) {
      if (this.ct) writeRow(this.ct[t2], i[t2]);
    }
    for (c = this.it - 1, a = e - 1; c >= t2 && a >= t2 && (this.ot[c] === i[a] || this.ct && compare(this.Xe, this.ot[c], i[a])); c--, a--) ;
    if (t2 === e && this.it === e) {
      this.ot = i;
      return;
    }
    if (e <= this.it && c - t2 > 64 && this.ct === void 0 && this.lt === void 0) {
      const s2 = t2 + (a - t2 >> 1);
      const n2 = i[s2];
      const r2 = Math.min(c, s2 + 32);
      let o2 = Math.max(t2, s2 - 32);
      while (o2 <= r2 && this.ot[o2] !== n2) o2++;
      if (o2 <= r2 && trySmallMove(this, i, e, t2)) return;
    }
    const _ = e - this.it;
    const y = a - t2 + 1;
    const A = new Array(e);
    const g = new Array(y);
    o = this.ct ? new Array(y) : void 0;
    h = this.lt ? new Array(y) : void 0;
    const R = _ < 0 ? stageRemoval(this, i, t2, c, a, A, g, o, h) : null;
    if (R !== null) {
      if (R.length !== 0) p = R;
    } else {
      w = /* @__PURE__ */ new Map();
      d = new Array(y);
      for (n = a; n >= t2; n--) {
        u = i[n];
        l = this.Xe ? this.Xe(u) : u;
        s = w.get(l);
        d[n - t2] = s === void 0 ? -1 : s;
        w.set(l, n);
      }
      for (s = t2; s <= c; s++) {
        u = this.ot[s];
        l = this.Xe ? this.Xe(u) : u;
        n = w.get(l);
        if (n !== void 0 && n !== -1) {
          A[n] = this.ht[s];
          g[n - t2] = this.ln[s];
          o && (o[n - t2] = this.ct[s]);
          h && (h[n - t2] = this.lt[s]);
          n = d[n - t2];
          w.set(l, n);
        } else {
          (p ??= []).push(this.ln[s]);
        }
      }
      try {
        for (n = t2; n <= a; n++) {
          if (g[n - t2] !== void 0) continue;
          (m ??= []).push(g[n - t2] = createOwner());
          if (false) ;
          r = n - t2;
          A[n] = runWithOwner(g[n - t2], f);
        }
      } catch (t3) {
        if (m) for (s = 0; s < m.length; s++) m[s].dispose();
        throw t3;
      }
    }
    for (s = 0; s < t2; s++) A[s] = this.ht[s];
    for (n = a + 1; n < e; n++) A[n] = this.ht[n - _];
    commitWindow(this, i, e, t2, c, a, g, o, h);
    this.ht = A;
    this.it = e;
    this.ot = i;
    if (p) for (s = 0; s < p.length; s++) p[s].dispose();
  }
}
function repeat(t, e, i) {
  const s = e;
  const n = {
    H: createOwner(),
    it: 0,
    wt: 0,
    dt: t,
    ft: s,
    ln: [],
    ht: [],
    Ot: i?.from,
    L: i?.fallback
  };
  const r = computed(updateRepeat.bind(n));
  r.l &= ~CONFIG_AUTO_DISPOSE;
  return accessor(r);
}
function updateRepeat() {
  this.H.Ke = getOwner();
  const t = this.dt();
  const e = this.Ot?.() || 0;
  runWithOwner(this.H, updateRepeatRows.bind(this, t, e));
  return this.ht;
}
function updateRepeatRows(t, e) {
  if (!t) {
    if (this.it !== 0) {
      this.H.dispose(false);
      this.ln = [];
      this.ht = [];
      this.it = 0;
      this.wt = 0;
    }
    if (this.L && !this.ht.length) {
      this.ln[0]?.dispose();
      this.ht[0] = runWithOwner(this.ln[0] = createOwner(), this.L);
    }
    return;
  }
  const i = e + t;
  const s = this.wt + this.it;
  const n = Math.max(e, this.wt);
  const r = Math.min(i, s);
  const o = new Array(t);
  const h = new Array(t);
  for (let t2 = n; t2 < r; t2++) {
    h[t2 - e] = this.ln[t2 - this.wt];
    o[t2 - e] = this.ht[t2 - this.wt];
  }
  try {
    for (let t2 = e; t2 < i; t2++) {
      if (t2 >= n && t2 < r) continue;
      o[t2 - e] = runWithOwner(h[t2 - e] = createOwner(), () => this.ft(t2));
    }
  } catch (t2) {
    for (let t3 = e; t3 < i; t3++) if ((t3 < n || t3 >= r) && h[t3 - e]) h[t3 - e].dispose();
    throw t2;
  }
  if (this.it === 0) this.ln[0]?.dispose();
  else for (let t2 = this.wt; t2 < s; t2++) if (t2 < e || t2 >= i) this.ln[t2 - this.wt].dispose();
  this.ht = o;
  this.ln = h;
  this.wt = e;
  this.it = t;
}
function compare(t, e, i) {
  return t ? t(e) === t(i) : true;
}

// node_modules/@solidjs/signals/dist/prod/store/hooks.js
var affectsHooks = null;

// node_modules/@solidjs/signals/dist/prod/store/thin.js
var $S = /* @__PURE__ */ Symbol();
var $DEEP = /* @__PURE__ */ Symbol();
setSlotUnobserved(release);
var staged = null;
installStoreHooks(() => {
}, () => {
  const e = staged;
  staged = null;
  if (e !== null) for (const n of e) release(n);
});
function release(e, n) {
  if (e.o !== null) return;
  if (e.ue !== NOT_PENDING || e.l & (CONFIG_OVERRIDE | CONFIG_HELD | CONFIG_GUESS)) return void (staged ??= /* @__PURE__ */ new Set()).add(e);
  if (e.T !== null && !n) return void (laneCarried ??= /* @__PURE__ */ new Set()).add(e);
  const t = e.O;
  const i = e.Xe;
  if (i === $TRACK) {
    if (t.k !== e || t.l && e.le !== t.v) return;
    t.k = null;
  } else if (i === $DEEP) {
    if (t.dv !== e) return;
    t.dv = null;
  } else if (t.n?.[i] === e) {
    if (!Object.is(e.le, seed(t, i))) return;
    delete t.n[i];
    t.q--;
  } else if (t.h?.[i] === e) {
    if (t.c !== null || e.le !== (valueOf(t, i) !== ABSENT)) return;
    delete t.h[i];
    t.q--;
  } else return;
  if (t.q === 0) {
    t.n = t.h = null;
    if (t.rr !== null && t.k === null) t.rr.live.delete(t);
  }
}
var laneCarried = null;
var ABSENT = /* @__PURE__ */ Symbol(0);
var DELEGATE = {};
var targets = /* @__PURE__ */ new WeakMap();
var hasOwn = Object.prototype.hasOwnProperty;
var lookupGetter = Object.prototype.__lookupGetter__;
var propertyIsEnumerable = Object.prototype.propertyIsEnumerable;
var writing = 0;
var guess = null;
var guessed = null;
var under = null;
var echo = null;
var userWrite = false;
var directCommit = false;
var isThin = (e) => e !== null && typeof e === "object" && e[$THIN] !== void 0;
function thinWrap(e, n = null, t = null) {
  const i = n?.map ?? targets;
  let r = i.get(e);
  if (r === void 0) {
    if (isThin(e)) {
      const i2 = e[$THIN].rr;
      if (n === null || i2 === n || t === null) return e;
      return n.map.get(chainSlot(t, e, false)).p;
    }
    const l = Array.isArray(e);
    r = {
      v: e,
      n: null,
      h: null,
      k: null,
      p: null,
      r: l,
      rr: n,
      dk: null,
      gone: false,
      pl: void 0,
      mk: null,
      dv: null,
      s: false,
      c: null,
      cv: null,
      hd: null,
      // Every field up front: one hidden class for every target.
      w: false,
      ws: 0,
      rt: null,
      x: false,
      q: 0,
      o: null,
      l: l && !!n?.opt,
      da: null,
      ks: null,
      over: false,
      lg: null,
      u: t,
      d: false,
      sv: null
    };
    const o = l ? [] : {};
    o[$S] = r;
    r.rt = t === null ? r : t.rt;
    r.p = new Proxy(o, BASE);
    i.set(e, r);
  }
  return r.p;
}
var wrap = thinWrap;
var held = (e, n) => !isThin(n) ? n : e.rr === null ? n[$THIN].rr === null ? n[$THIN].v : n : n[$THIN].rr === e.rr ? n[$THIN].v : chainSlot(e, n);
function reach(e, n) {
  if (writing !== 0 && e.rr === null && e.ws === session) {
    const e2 = n[$THIN];
    if (e2) e2.ws = session;
  }
  return n;
}
function child(e, n) {
  if (e.s) {
    const t2 = e.rr === null || !isWrappable(n) ? void 0 : e.rr.map.get(isThin(n) && n[$THIN].rr !== e.rr ? chainSlot(e, n, false) : n);
    return t2 !== void 0 && t2.c !== null ? t2.p : n;
  }
  if (!isWrappable(n) || isRawValue(n)) return n;
  const t = wrap(n, e.rr, e);
  reach(e, t);
  return t;
}
var scopes = [];
var session = 0;
var sessions = 0;
var scopeOf = (e) => e.rr ?? e.rt;
function inDraft(e) {
  if (writing !== 0) {
    const n = scopeOf(e);
    if (scopes[0] === n || scopes.includes(n) || e.rr === null && e.ws === session) return true;
    if (userWrite && e.rr?.ow && !scopes[scopes.length - 1].opt) return true;
  }
  return writeOverride && e.rr !== null;
}
var unwrapThin = (e) => isThin(e) ? e[$THIN].v : e;
var writerView = false;
var placed = /* @__PURE__ */ new WeakMap();
var draftRead = null;
function peek(e, n, t = 0) {
  if (writerView && guessed !== null && n.rr?.opt) return guessed(e);
  if (guessed !== null && n.rr?.opt && inDraft(n)) {
    if (userWrite) {
      const i = guessed(e);
      if (t && context === null) {
        const r = t === 1 ? placed.get(n.v) : void 0;
        if (r !== void 0) {
          const n2 = isWrappable(r[1]) ? r[1][e.Xe] : void 0;
          if (isWrappable(i)) i !== n2 && placed.set(i, [r[0], n2]);
          else if (!Object.is(i, n2)) read(r[0]);
        }
        if (e.l & CONFIG_GUESS && (t === 1 || i === ABSENT !== (under(e) === ABSENT))) read(e);
      }
      return i;
    }
    if (e.l & CONFIG_GUESS) return under(e);
  }
  if (inDraft(n)) {
    if (e.ue === NOT_PENDING) return e.le;
    if (t === 1 && userWrite && (e.l & (CONFIG_HELD | CONFIG_OVERRIDE)) === CONFIG_HELD) draftRead = txOf(e);
    return e.ue;
  }
  return tracking || false ? untrack(() => read(e)) : read(e);
}
function seed(e, n) {
  return e.c !== null ? DELEGATE : hasOwn.call(e.v, n) ? e.v[n] : ABSENT;
}
var chainEq = (e, n) => (t, i) => {
  const through = (t2) => t2 === DELEGATE ? untrack(() => innerValue(e, n)) : t2;
  return Object.is(through(t), through(i));
};
var innerValue = (e, n) => inner(e, () => valueOf(e.c[$THIN], n));
function nodeOf(e, n, t = seed(e, n)) {
  const i = e.n ??= /* @__PURE__ */ Object.create(null);
  let r = i[n];
  if (r === void 0) {
    r = i[n] = slot(e, t, e.c !== null ? chainEq(e, n) : Object.is, n);
    e.q = (e.q || 0) + 1;
    if (!hasOwn.call(e.v, n)) e.x = true;
    if (e.rr !== null) e.rr.live.add(e);
  }
  return r;
}
function holdsKeys(e) {
  const n = e.k;
  const t = getObserver();
  if (n === null || t === null || inDraft(e)) return false;
  const i = n.Ze;
  return i !== null && i.u === t && (!(t.R & REACTIVE_RECOMPUTING_DEPS) || i.Ne === t.de);
}
var obsParent = thinParents;
function rootOf(e) {
  for (let n; (n = obsParent.get(e)) !== void 0; ) e = n[0];
  return e;
}
function noteParent(e, n, t) {
  const i = e?.[$THIN];
  if (i !== void 0 && i !== n && !obsParent.has(i) && rootOf(n) !== i) obsParent.set(i, [n, t]);
}
function slot(e, n, t, i) {
  for (let n2 = e; n2 !== null && !n2.d; n2 = n2.u) n2.d = true;
  const r = slotSignal(n, t, e, i, false);
  if (e.rr !== null) r.l |= CONFIG_NO_SNAPSHOT;
  if (affectsHooks !== null) affectsHooks.ro(e, r, i);
  return r;
}
GlobalQueue.so = {
  node: (e, n) => e.l && L.ix(n) !== -2 ? keyNode(e) : nodeOf(e, n),
  target: (e, n) => isThin(e) ? e[$THIN] : isWrappable(e) ? (n?.map ?? targets).get(e) : void 0,
  keys: keysOf,
  value: valueOf,
  sub: (e) => subChains.get(e)?.values() ?? [],
  view: (e) => void (writerView = e)
};
function valueOf(e, n, t = 0) {
  if (e.l) {
    const i2 = L.ix(n);
    if (i2 !== -2) return L.value(e, i2, t);
  }
  const i = e.n?.[n];
  const r = i !== void 0 ? peek(i, e, t) : seed(e, n);
  return r === DELEGATE ? innerValue(e, n) : r;
}
function keysOf(e) {
  const n = e.n;
  if (e.r) {
    if (!e.w && !e.x && e.c === null && e.k === null) return ownOf(e.v);
    const t2 = valueOf(e, "length");
    const i2 = [];
    for (let n2 = 0; n2 < t2; n2++) if (valueOf(e, n2) !== ABSENT) i2.push("" + n2);
    i2.push("length");
    const meta = (e2) => e2 !== "length" && (typeof e2 === "symbol" || "" + (+e2 >>> 0) !== e2);
    for (const n2 of e.mk ??= Reflect.ownKeys(e.v).filter(meta)) if (valueOf(e, n2) !== ABSENT) i2.push(n2);
    if (n !== null) {
      for (const t3 of Reflect.ownKeys(n)) if (meta(t3) && !hasOwn.call(e.v, t3) && peek(n[t3], e, 2) !== ABSENT) i2.push(t3);
    }
    return i2;
  }
  if (e.c !== null) {
    const t2 = keysOf(e.c[$THIN]).filter((n2) => valueOf(e, n2) !== ABSENT);
    if (n !== null) {
      for (const i2 of Reflect.ownKeys(n)) if (!t2.includes(i2) && valueOf(e, i2) !== ABSENT) t2.push(i2);
    }
    return t2;
  }
  const t = ownOf(e.v);
  if (n === null || !(e.gone || e.x)) return t;
  const i = e.gone ? t.filter((t2) => n[t2] === void 0 || peek(n[t2], e, 2) !== ABSENT) : t;
  if (e.x) {
    for (const t2 of Reflect.ownKeys(n)) if (!hasOwn.call(e.v, t2) && peek(n[t2], e, 2) !== ABSENT) i.push(t2);
  }
  return i;
}
var CHAINED = [];
var L = null;
function keyNode(e) {
  if (e.k === null) {
    e.k = e.l ? slot(e, e.c !== null ? CHAINED : e.v, L.eq(e), $TRACK) : slot(e, 0, isEqual, $TRACK);
    if (e.rr !== null) e.rr.live.add(e);
  }
  return e.k;
}
function track(e) {
  if (!inDraft(e) && getObserver() !== null) {
    read(keyNode(e));
    if (e.ks) for (const [n, t] of e.ks) t.l & (CONFIG_GUESS | CONFIG_OVERRIDE) || n === question ? read(t) : e.ks.delete(n);
  }
}
function put(e, n, t) {
  for (let n2 = e; n2 !== null && n2.sv !== null; n2 = n2.u) n2.sv = null;
  if (directCommit) {
    n.le = typeof t === "function" ? t(n.le) : t;
    return;
  }
  if (guess !== null && userWrite && e.rr?.opt) {
    guess(n, t);
    (e.rr.g ??= /* @__PURE__ */ new Set()).add(n);
  } else {
    if (userWrite && e.rr?.node && (n.l & (CONFIG_HELD | CONFIG_MANUAL_WRITE)) === CONFIG_HELD && txOf(n) !== flushTransaction) heldHit = e.rr.node;
    setSignal(n, t);
    if (e.dv !== null && n !== e.dv) setSignal(e.dv, (e2) => e2 + 1);
    if (e.rr !== null) userWrite ? n.l |= CONFIG_MANUAL_WRITE : (n.l &= ~CONFIG_MANUAL_WRITE, holdWithDerive(e, n));
    if (holdIn !== null && n.ue !== NOT_PENDING && !(n.l & (CONFIG_HELD | CONFIG_OVERRIDE))) holdNode(n, holdIn);
    if (!userWrite && !e.rr?.opt && flushTransaction === null && n.l & CONFIG_HELD) joinFuture(txOf(n));
  }
}
var holdIn = null;
var bumpFor = null;
var bumped = false;
function write(e, n, t, i = write) {
  if (userWrite && e.c !== null && e.rr !== null && !e.rr.opt) e.r ? privatize(e) : overlays(e.rr).has(e) || overlays(e.rr).set(e, null);
  if (e.l) {
    const i2 = L.ix(n);
    if (i2 !== -2) return L.write(e, i2, t);
  }
  const r = e.n?.[n];
  if ((!e.w || r === void 0) && Object.is(seed(e, n), t)) return;
  if (t === ABSENT) e.gone = true;
  const l = r ?? nodeOf(e, n);
  let o = i !== write ? i : peek(l, e);
  if (o === DELEGATE) o = innerValue(e, n);
  if (echo !== null && userWrite && e.rr?.opt && isWrappable(t)) {
    const e2 = l.l & CONFIG_GUESS ? under(l) : l.le;
    if (e2 !== t && echo(e2, t)) t = e2;
  }
  if (Object.is(o, t) && (userWrite || !(l.l & CONFIG_GUESS))) {
    if (userWrite && guessed !== null && l.l & CONFIG_GUESS && context === null) read(l);
    return;
  }
  put(e, l, typeof t === "function" ? () => t : t);
  e.w = true;
  const u = e.h?.[n];
  if (u !== void 0) put(e, u, t !== ABSENT);
  if (e.k !== null && !e.l && (e.r ? n !== "length" : o === ABSENT || t === ABSENT)) {
    if (bumpFor === e) return void (bumped = true);
    let n2 = e.k;
    if (userWrite && guess !== null && !e.r && e.rr?.opt && n2.l & CONFIG_GUESS && n2.T.ce !== question) {
      const t2 = e.ks ??= /* @__PURE__ */ new Map();
      let i2 = t2.get(question);
      if (i2 === void 0) {
        t2.set(question, i2 = slot(e, 0, isEqual, $TRACK));
        forEachDependent(n2, (e2) => link(i2, e2));
      }
      n2 = i2;
    }
    put(e, n2, (e2) => e2 + 1);
  }
}
function linkedTo(e, n) {
  for (let t = n.o; t !== null; t = t.t) if (t.u === e) return true;
  return false;
}
function feeds(e, n) {
  for (let t = e.C; t; t = t.G) {
    const e2 = t.S;
    if (e2 === n || e2.he > n.he && feeds(e2, n)) return true;
  }
  return false;
}
var stands = () => false;
var serving = null;
var standing = null;
function pullFamily(e) {
  const n = e.rr.node;
  if (n === null || inDraft(e)) return;
  const t = context;
  if (t?.o && feeds(n, t)) return;
  if (n.m & (STATUS_PENDING | STATUS_ERROR) || n.l & CONFIG_STAGED_ERROR) {
    if (verdict === null && n.m & STATUS_PENDING) {
      const n2 = stands(e);
      if (n2) return void (n2 === 2 ? serving = context : n2 === 3 && (standing = context));
    }
    if (t !== null && t.i === EFFECT_RENDER && n.m & STATUS_PENDING && n.l & CONFIG_HELD && flushTransaction !== txOf(n) && !linkedTo(t, n)) return;
    if (t?.C !== void 0 && n.l & CONFIG_STAGED_ERROR) link(n, t);
    if (observeFlightHook && n.l & CONFIG_VERDICT && !(n.R & EFFECT_RENDER << 21) && tracking) {
      for (let e2 = n.C; e2; e2 = e2.G) if (e2.S.m & STATUS_PENDING) read(e2.S);
    }
    read(n);
  } else {
    let t2 = context;
    if (t2?.Qe) t2 = t2.Ke;
    if (t2) pullComputed(n, t2);
    untrack(() => read(n));
    if (observeFlightHook && n.l & CONFIG_VERDICT && !(n.R & EFFECT_RENDER << 21) && tracking) {
      const t3 = e.rr;
      t3.w = 0;
      for (let e2 = n.C; e2; e2 = e2.G) if (e2.S.m & STATUS_PENDING) t3.w = 1, read(e2.S);
    }
  }
}
function holdWithDerive(e, n) {
  const t = e.rr.node;
  if (laneStageHook && passLane !== null && n.ue !== NOT_PENDING && !(n.l & CONFIG_OVERRIDE)) {
    list(n, passLane);
    n.l |= CONFIG_OVERRIDE;
    return;
  }
  if (t !== null && t.l & CONFIG_HELD && n.ue !== NOT_PENDING && !(n.l & (CONFIG_HELD | CONFIG_OVERRIDE))) {
    holdNode(n, txOf(t));
    n.T.Ve = t.T.Ve;
  }
}
function pairLate(e, n) {
  const t = n.le;
  const i = n.ue;
  const r = e.rr;
  const l = e.r ? r.key : null;
  if (e.s || l === void 0 || !isWrappable(t) || !isWrappable(i) || Array.isArray(t) !== Array.isArray(i) || protoOf(t) !== protoOf(i) || l !== null && l(t) !== l(i) || r.map.has(t) || r.map.has(i)) return;
  for (const n2 of Reflect.ownKeys({
    ...e.v,
    ...e.n
  })) {
    const r2 = e.n[n2];
    const l2 = r2 ? r2.le : e.v[n2];
    if (l2 === i || (r2 && r2.ue !== NOT_PENDING ? r2.ue : l2) === t) return;
  }
  if (!stageRow(r, t, i, n)) return;
  n.ue = NOT_PENDING;
  n.l &= ~CONFIG_HELD;
}
function stageRow(e, n, t, i) {
  const r = wrap(n, e)[$THIN];
  if (r.rr !== e) return false;
  const l = i.T;
  for (const e2 of Reflect.ownKeys({
    ...n,
    ...t
  })) {
    const i2 = hasOwn.call(t, e2) ? t[e2] : ABSENT;
    if (!Object.is(hasOwn.call(n, e2) ? n[e2] : ABSENT, i2)) {
      const n2 = nodeOf(r, e2);
      n2.ue = i2;
      holdNode(n2, l.Re);
      n2.T.Ve = l.Ve;
    }
  }
  r.w = r.gone = true;
  return true;
}
function thinRunDirect(e) {
  const n = directCommit;
  directCommit = true;
  try {
    e();
  } finally {
    directCommit = n;
  }
}
function writeSlot(e, n, t) {
  if (e.r) {
    const i = valueOf(e, "length");
    if (n === "length") {
      for (let n2 = t; n2 < i; n2++) write(e, n2, ABSENT);
    } else if (typeof n === "string" && "" + (+n >>> 0) === n) {
      if (+n >= i) write(e, "length", +n + 1);
    }
  }
  write(e, n, t);
}
function famGuessing(e) {
  if (e.g) {
    for (const n of e.g) if (carries(n)) return true;
  }
  return false;
}
var Box = class {
  d;
  constructor(e) {
    this.d = e;
  }
};
var carries = (e) => e != null && (e.l & CONFIG_OVERRIDE) !== 0;
function hasGuess(e) {
  if (carries(e.k)) return true;
  if (e.n !== null) {
    for (const n of Reflect.ownKeys(e.n)) if (carries(e.n[n])) return true;
  }
  return false;
}
var polluting = (e, n) => n === "__proto__" || n === "prototype" || n === "constructor" && inDraft(e);
var protoOf = Object.getPrototypeOf;
var arraySlice = Array.prototype.slice;
function thinSlice(e, n) {
  if (e || n !== void 0) return arraySlice.call(this, e, n);
  const t = this[$THIN], i = this.length, r = new Array(i), l = tracking && context !== null, o = t.rr === null && t.c === null && (!l || standing === null) && (getObserver() !== null || (verdict === null || affectsHooks === null) && true) && !inDraft(t);
  for (let e2 = 0, n2, u; e2 < i; e2++) {
    if (o && (u = t.n?.[e2]) !== void 0) {
      n2 = l ? read(u) : peek(u, t, 1);
      if (n2 === null || typeof n2 !== "object") {
        if (n2 !== ABSENT) {
          r[e2] = n2;
          continue;
        }
      } else if (u.pxv === n2) {
        r[e2] = u.px;
        continue;
      } else if (!(n2 instanceof Box)) {
        const i2 = child(t, n2);
        if (signalHook !== null) noteParent(i2, t, e2);
        r[e2] = u.px = i2;
        u.pxv = n2;
        continue;
      }
    }
    if ((n2 = this[e2]) !== void 0 || e2 in this) r[e2] = n2;
  }
  return r;
}
function frameRead2(e, n, t) {
  let i;
  if (standing !== null && standing === context && t && (n.l & (CONFIG_HELD | CONFIG_OVERRIDE)) === CONFIG_HELD) link(n, context), staleReader(context, txOf(n)), i = n.le;
  else i = t ? read(n) : peek(n, e, 1);
  if (serving !== null && serving === context && n.l & CONFIG_GUESS) i = guessed(n);
  return i;
}
var ownOf = (e) => {
  const n = Object.getOwnPropertyNames(e), t = Object.getOwnPropertySymbols(e);
  return t.length ? n.concat(t) : n;
};
var NONE = /* @__PURE__ */ Object.create(null);
var protoNode = (e) => e.o ??= slot(e, protoOf(e.v), Object.is, "[[Prototype]]");
var protoNow = (e) => e.o ? peek(e.o, e) : protoOf(e.v);
function ownKeysOf(e) {
  if (e.c !== null) return CHAIN.ownKeys({
    [$S]: e
  });
  if (verdict !== null && affectsHooks !== null && getObserver() === null) affectsHooks.io(e, void 0);
  if (e.rr !== null) pullFamily(e);
  track(e);
  return keysOf(e);
}
installStoreKeys(ownKeysOf);
var BASE = {
  get(e, n, t) {
    const i = e[$S];
    if (verdict !== null && affectsHooks !== null && getObserver() === null) affectsHooks.io(i, typeof n === "symbol" ? void 0 : n);
    if (i.c !== null) return CHAIN.get(e, n, t);
    const r = typeof n === "symbol";
    if (r) {
      if (n === $THIN) return i;
      if (n === $PROXY) return t;
      if (n === $TARGET || n === $RECORD) return void 0;
      if (n === $REFRESH) return i.rr?.node ?? void 0;
    }
    if (i.rr !== null) pullFamily(i);
    if (r && n === $TRACK) return track(i), void 0;
    const l = tracking && context !== null && !inDraft(i);
    let o = i.n?.[n];
    if (i.l && !r) {
      const e2 = L.ix(n);
      if (e2 !== -2) return L.get(i, e2, l);
    }
    if (o === void 0) {
      const e2 = hasOwn.call(i.v, n);
      if (!e2 && polluting(i, n)) return void 0;
      let r2 = i.v;
      if (!e2 && !i.r && (i.o || protoOf(i.v) !== Object.prototype)) r2 = (l ? read(protoNode(i)) : protoNow(i)) ?? NONE;
      if (e2 ? !l && lookupGetter.call(i.v, n) !== void 0 : n in r2) {
        const e3 = Reflect.get(r2, n, t);
        return typeof e3 === "function" ? e3 === arraySlice ? thinSlice : e3 : child(i, e3);
      }
      if (!l) {
        if (!e2) return void 0;
        const t2 = child(i, i.v[n]);
        if (signalHook !== null) noteParent(t2, i, n);
        return t2;
      }
      o = nodeOf(i, n, e2 && lookupGetter.call(i.v, n) !== void 0 ? new Box(Object.getOwnPropertyDescriptor(i.v, n)) : seed(i, n));
    }
    if ((o.l & (CONFIG_HELD | CONFIG_GUESS)) === CONFIG_HELD && i.rr !== null) pairLate(i, o);
    const u = frameRead2(i, o, l);
    if (u === null || typeof u !== "object")
      return u !== ABSENT ? u : polluting(i, n) ? void 0 : Reflect.get(protoOf(i.v) ?? {}, n, t);
    if (o.pxv === u) return reach(i, o.px);
    if (u instanceof Box) return u.d.get ? u.d.get.call(t) : child(i, u.d.value);
    const f = child(i, u);
    if (signalHook !== null) noteParent(f, i, n);
    o.px = f;
    o.pxv = u;
    return f;
  },
  has(e, n) {
    const t = e[$S];
    if (t.c !== null) return CHAIN.has(e, n);
    if (verdict !== null && affectsHooks !== null && getObserver() === null) affectsHooks.io(t, n);
    if (n === $THIN || n === $PROXY || n === $TRACK) return true;
    if (t.rr !== null) pullFamily(t);
    if (t.l) {
      const e2 = L.ix(n);
      if (e2 !== -2) return L.has(t, e2, !inDraft(t) && getObserver() !== null);
    }
    if (!inDraft(t) && getObserver() !== null) {
      const e2 = t.h ??= /* @__PURE__ */ Object.create(null);
      if (e2[n] === void 0) {
        const i2 = t.n?.[n];
        const r = i2 !== void 0 && !(i2.l & CONFIG_OVERRIDE) && i2.ue !== NOT_PENDING;
        const l = r ? i2.le !== ABSENT : i2 !== void 0 ? peek(i2, t, 2) !== ABSENT : hasOwn.call(t.v, n);
        const o = e2[n] = slot(t, l, isEqual, n);
        if (r && i2.ue !== ABSENT !== l) {
          o.ue = !l;
          const e3 = i2.T?.Re;
          if (e3) list(o, e3), o.l |= i2.l & CONFIG_HELD;
          else queuePendingNode(o);
        }
        t.q = (t.q || 0) + 1;
        if (t.rr !== null) t.rr.live.add(t);
      }
      return read(e2[n]);
    }
    if (t.n?.[n] === void 0) return n in t.v;
    const i = valueOf(t, n, 2);
    return i !== ABSENT || !hasOwn.call(t.v, n) && n in t.v;
  },
  ownKeys: (e) => ownKeysOf(e[$S]),
  getOwnPropertyDescriptor(e, n) {
    const t = e[$S];
    if (t.c !== null) return CHAIN.getOwnPropertyDescriptor(e, n);
    if (verdict !== null && affectsHooks !== null && getObserver() === null) affectsHooks.io(t, n);
    if (t.r && n === "length") return {
      value: valueOf(t, n),
      writable: true,
      enumerable: false,
      configurable: !Array.isArray(e)
    };
    const i = holdsKeys(t) || BASE.has(e, n) ? valueOf(t, n) : ABSENT;
    if (i === ABSENT) return void 0;
    if (i instanceof Box) return i.d.get || i.d.set ? {
      ...i.d,
      configurable: true
    } : {
      ...i.d,
      value: child(t, i.d.value),
      configurable: true
    };
    const r = Object.getOwnPropertyDescriptor(t.v, n);
    if (r && (r.get || r.set)) return r.configurable = true, r;
    return {
      value: child(t, i),
      writable: true,
      enumerable: r ? r.enumerable : true,
      configurable: true
    };
  },
  defineProperty(e, n, t) {
    const i = e[$S];
    if (!inDraft(i)) return true;
    if (n === "__proto__") return true;
    if (!t.get && !t.set && t.enumerable !== false && t.writable !== false) writeSlot(i, n, held(i, t.value));
    else write(i, n, new Box(t.get || t.set ? t : {
      ...t,
      value: unwrapThin(t.value)
    }));
    return true;
  },
  set(e, n, t) {
    const i = e[$S];
    if (!inDraft(i)) return true;
    if (n === "__proto__") return true;
    if (i.c !== null && i.c[$THIN].rr?.node?.m & STATUS_UNINITIALIZED) return true;
    if (i.s) return rawThin(t), writeSlot(i, n, t), true;
    const r = i.c !== null && isThin(t) && unwrapThin(t) === valueOf(i.c[$THIN], n) ? t[$THIN].v : held(i, t);
    if (i.rr?.opt && !userWrite && guessed !== null && isWrappable(r)) {
      const e2 = valueOf(i, n);
      let t2 = isWrappable(e2) ? i.rr.map.get(e2) : void 0;
      const l = i.rr.key;
      const o = l ? l(r) : void 0;
      if (t2 === void 0 || t2.r !== Array.isArray(r) || !famGuessing(i.rr) || i.l && o !== void 0 && keyAt(l, t2) !== o) {
        t2 = void 0;
        if (o !== void 0) {
          for (const e3 of i.rr.live) if (e3 !== i && e3.r === Array.isArray(r) && hasGuess(e3) && l(e3.p) === o) {
            t2 = e3;
            break;
          }
        }
      }
      if (t2 !== void 0) {
        thinReconcile(t2.p, r, i.rr.key ?? null, 0);
        if (e2 !== t2.v) writeSlot(i, n, t2.v);
        return true;
      }
      if (o !== void 0 && i.l && carries(i.k)) for (const e3 of L.screen(i)) {
        const t3 = isWrappable(e3) ? i.rr.map.get(e3)?.c : null;
        if (t3 && l(t3) === o) return thinReconcile(t3, r, l, 0), writeSlot(i, n, chainSlot(i, t3)), true;
      }
    }
    writeSlot(i, n, r);
    return true;
  },
  deleteProperty(e, n) {
    const t = e[$S];
    if (inDraft(t)) write(t, n, ABSENT);
    return true;
  },
  getPrototypeOf: (e) => protoNow(e[$S]),
  setPrototypeOf: () => false
};
var inner = (e, n) => {
  if (!inDraft(e)) return n();
  const t = writerView;
  writerView ||= userWrite;
  try {
    return untrack(n);
  } finally {
    writerView = t;
  }
};
function chainTracked(e) {
  if (inDraft(e) || getObserver() === null) return false;
  read(e.cv ??= slot(e, 0, isEqual, $PROXY));
  return true;
}
function chainHas(e, n) {
  if (n === $THIN || n === $PROXY || n === $TRACK) return true;
  if (e.rr !== null) pullFamily(e);
  const t = chainTracked(e);
  if (e.l) {
    const i2 = L.ix(n);
    if (i2 !== -2) return L.has(e, i2, t);
  }
  let i = e.n?.[n];
  if (i === void 0 && t) i = nodeOf(e, n);
  const r = i === void 0 ? DELEGATE : t ? read(i) : peek(i, e);
  return r === DELEGATE ? inner(e, () => n in e.c) : r !== ABSENT;
}
function chainGet(e, n, t) {
  if (n === $THIN) return e;
  if (n === $PROXY) return t;
  if (n === $REFRESH) return e.rr?.node ?? void 0;
  if (e.rr !== null) pullFamily(e);
  const i = chainTracked(e);
  if (n === $TRACK) return track(e), inner(e, () => e.c[$TRACK]);
  if (e.l) {
    const t2 = L.ix(n);
    if (t2 !== -2) return L.get(e, t2, i);
  }
  let r = e.n?.[n];
  const l = e.c[$THIN];
  if (r === void 0 && !hasOwn.call(l.v, n) && l.n?.[n] === void 0 && n in l.v) return e.c[n];
  if (r === void 0 && i) r = nodeOf(e, n);
  const o = r === void 0 ? DELEGATE : i ? read(r) : peek(r, e);
  if (i && o !== DELEGATE && r.l & CONFIG_GUESS) inner(e, () => e.c[n]);
  if (o === DELEGATE) {
    const t2 = inner(e, () => e.c[n]);
    return e.rr !== null && isThin(t2) && t2[$THIN].rr !== e.rr ? subChain(e, n, t2) : t2;
  }
  return o === ABSENT ? void 0 : child(e, o);
}
var CHAIN = {
  get: (e, n, t) => chainGet(e[$S], n, t),
  has: (e, n) => chainHas(e[$S], n),
  ownKeys(e) {
    const n = e[$S];
    if (n.rr !== null) pullFamily(n);
    if (chainTracked(n)) track(n), Reflect.ownKeys(n.c);
    return keysOf(n);
  },
  getOwnPropertyDescriptor(e, n) {
    const t = e[$S];
    if (t.r && n === "length") return {
      value: valueOf(t, n),
      writable: true,
      enumerable: false,
      configurable: false
    };
    if (!chainHas(t, n)) return void 0;
    return {
      value: chainGet(t, n, t.p),
      writable: true,
      enumerable: true,
      configurable: true
    };
  }
};
var subChains = /* @__PURE__ */ new WeakMap();
var rowChains = /* @__PURE__ */ new WeakMap();
var chainRaws = /* @__PURE__ */ new WeakSet();
function subChain(e, n, t) {
  let i = subChains.get(e);
  if (i === void 0) subChains.set(e, i = /* @__PURE__ */ new Map());
  const r = t[$THIN].r;
  let l;
  if (e.r && (l = rowChains.get(e)) === void 0) rowChains.set(e, l = /* @__PURE__ */ new WeakMap());
  let o = l !== void 0 ? l.get(t) : i.get(n);
  if (o === void 0 || o.r !== r) {
    const n2 = r ? [] : {};
    chainRaws.add(n2);
    thinWrap(n2, e.rr, e);
    o = e.rr.map.get(n2);
    if (l !== void 0) l.set(t, o);
  }
  if (i.get(n) !== o) i.set(n, o);
  if (o.c !== null || !o.w) chainTo(o, t);
  return o.p;
}
var thinChain = (e, n) => chainTo(e[$THIN], n);
function chainTo(e, n) {
  if (e.c === n) return;
  const t = e.c;
  e.c = n;
  giveWay(e, t === null);
}
function giveWay(e, n) {
  if (e.n !== null) for (const n2 of Reflect.ownKeys(e.n)) put(e, e.n[n2], () => DELEGATE);
  if (e.l ? e.k !== null : n && e.k !== null) put(e, e.k, e.l ? () => CHAINED : (e2) => e2 + 1);
  if (e.cv !== null) put(e, e.cv, (e2) => e2 + 1);
}
var overlays = (e) => e.ov ??= /* @__PURE__ */ new Map();
function answered(e) {
  const n = e.rr.ov;
  if (n === void 0 || userWrite) return;
  for (const [t, i] of n) {
    let r = t;
    while (r !== null && r !== e) r = r.u;
    if (r === null) continue;
    n.delete(t);
    if (t.c === null) i !== null && chainTo(t, i);
    else giveWay(t, true);
  }
}
function privatize(e) {
  const n = e.c[$THIN];
  overlays(e.rr).set(e, e.c);
  unchain(e, (t) => {
    const i = valueOf(n, t);
    return isWrappable(i) && !n.s && !isRawValue(i) ? unwrapThin(subChain(e, t, child(n, i))) : i;
  });
}
function chainSlot(e, n, t = true) {
  const i = e.rr.cm ??= /* @__PURE__ */ new WeakMap();
  let r = i.get(n);
  if (r === void 0) {
    i.set(n, r = Array.isArray(n) ? [] : {});
    chainRaws.add(r);
    thinWrap(r, e.rr, e);
    chainTo(e.rr.map.get(r), n);
  } else if (t) {
    const t2 = e.rr.map.get(r);
    chainTo(t2, n);
    answered(t2);
  }
  return r;
}
function unchain(e, n = (n2) => valueOf(e.c[$THIN], n2)) {
  const t = e.c[$THIN];
  const fix = (e2, t2) => {
    if (e2.le === DELEGATE) e2.le = n(t2);
    if (e2.ue === DELEGATE) e2.ue = n(t2);
  };
  if (e.n !== null) for (const n2 of Reflect.ownKeys(e.n)) fix(e.n[n2], n2);
  const row = (n2) => e.l && L.ix(n2) !== -2;
  for (const i of keysOf(t)) if (e.n?.[i] === void 0 && !row(i)) nodeOf(e, i, n(i));
  for (const n2 of ownOf(e.v)) if (e.n?.[n2] === void 0 && !row(n2)) nodeOf(e, n2, ABSENT);
  if (e.l) L.unchain(e, keysOf(t), n);
  e.c = null;
  e.w = e.gone = true;
  if (e.cv !== null) put(e, e.cv, (e2) => e2 + 1);
}
function replace(e, n) {
  if (n === e.v && e.n === null && e.k === null) return;
  for (const t of keysOf(e)) if (!hasOwn.call(n, t)) write(e, t, ABSENT);
  for (const t of ownOf(n)) write(e, t, e.s ? n[t] : held(e, n[t]));
}
function thinSetter(e, n, t = true) {
  if (writeHook !== null) writeHook(e);
  const i = userWrite;
  userWrite = t;
  const r = L === null ? 0 : L.mark();
  const l = e[$THIN];
  scopes.push(scopeOf(l));
  writing++;
  const o = session, u = l.ws;
  l.ws = session = ++sessions;
  let f;
  try {
    f = n(e);
    if (false) ;
    if (f !== void 0 && f !== e && isWrappable(f)) {
      const n2 = e[$THIN];
      replace(n2, unwrapThin(f));
    }
  } finally {
    if (L !== null) L.close(r);
    if (!--writing && draftRead !== null) joinFuture(draftRead), draftRead = null;
    scopes.pop();
    session = o;
    l.ws = u;
    userWrite = i;
  }
  const s = heldHit;
  if (s !== null && writing === 0) {
    heldHit = null;
    if (!(s.R & REACTIVE_DIRTY)) {
      s.R = s.R & ~REACTIVE_CHECK | REACTIVE_DIRTY;
      insertIntoHeap(s, dirtyQueue);
      schedule();
    }
  }
}
var heldHit = null;
function createThinStore(e, n, t) {
  const i = unwrapThin(e);
  if (n) {
    if (Array.isArray(i)) for (const e2 of i) rawThin(e2);
    else for (const e2 in i) rawThin(i[e2]);
  }
  const r = wrap(i);
  if (signalHook !== null) signalHook(r[$THIN]);
  if (n) r[$THIN].s = true;
  return [r, (e2) => thinSetter(r, e2)];
}
function rawThin(e) {
  if (!isWrappable(e) || isThin(e)) return;
  markRaw(e);
}
function thinListRoot(e) {
  const n = e[$THIN];
  if (!n.r && n.c === null) {
    n.rr.map.set(n.v = [], n);
    n.r = true;
    if (n.l = !!n.rr.opt) L.root(n);
  }
}
function thinReconcile(e, n, t, i = 1) {
  reconcileTarget(e[$THIN], n, t, i);
}
var sentFor = null;
var sentSet = null;
function resent(e, n, t) {
  if (e.r) {
    if (n.length < 9) return n.includes(t);
    if (sentFor !== n) sentFor = n, sentSet = new Set(n);
    return sentSet.has(t);
  }
  for (const e2 in n) if (n[e2] === t) return true;
  return false;
}
var curOf = (e, n) => !e.w && e.c === null ? seed(e, n) : valueOf(e, n);
function keyOf(e, n, t) {
  if (!isWrappable(t)) return void 0;
  const i = e.get(t);
  return i !== void 0 && (i.w || i.c !== null) ? keyAt(n, i) : n(t);
}
function keyAt(e, n) {
  const t = e.k;
  if (t !== void 0 && n.c === null && n.o === null) {
    const e2 = valueOf(n, t);
    if (e2 === ABSENT ? !(t in n.v) : e2 === null || typeof e2 !== "object") return e2 === ABSENT ? void 0 : e2;
  }
  return e(n.p);
}
var kept = (e, n, t, i, r) => e.rr === null && t.get(i)?.sv === r && !t.has(r) && !resent(e, n, i);
function merge2(e, n, t, i, r, l, o) {
  if (r === l) {
    if (isWrappable(l)) {
      const n2 = t.get(r);
      if (n2?.w) n2.ws = e.ws, reconcileTarget(n2, l, i, 0), n2.w = false;
    }
    return l;
  }
  if (typeof l !== "object" || l === null) return l;
  if (e.rr === null && t.get(r) === void 0 && !isThin(l)) return l;
  if (kept(e, n, t, r, l)) return r;
  if (e.rr !== null && isThin(l) && l[$THIN].rr !== e.rr) return chainSlot(e, l);
  if (isThin(l) && isThin(l = held(e, l))) return l;
  if (r === l || !isWrappable(r) || !isWrappable(l) || Array.isArray(r) !== Array.isArray(l)) return l;
  const u = t.get(r);
  if (u === void 0 || u.c !== null || t.has(l) || resent(e, n, r)) return l;
  if (!u.d && i !== null && e.rr === null && !o) return l;
  if (i !== null && !o) {
    const e2 = u.w || u.c !== null ? keyAt(i, u) : i(r);
    if (e2 !== void 0 && e2 !== i(l)) return l;
  }
  u.ws = e.ws;
  reconcileTarget(u, l, i, 0);
  if (e.rr === null) u.sv = l;
  return r;
}
function reconcileTarget(e, n, t, i) {
  const r = e.p;
  if (i === 1 && e.rr !== null) {
    if (isThin(n) && n[$THIN].rr !== e.rr) return chainTo(e, n), answered(e);
    if (e.c !== null) unchain(e);
  }
  n = unwrapThin(n);
  if (n === e.v && e.n === null && !(e.l && (e.k !== null || e.da !== null))) return;
  if (i && t !== null) {
    const l2 = t(r);
    if (l2 !== void 0 && l2 !== t(n)) {
      if (i > 1) throw new Error("");
      return replace(e, n);
    }
  }
  if (e.s && e.rr === null) {
    if (e.r) {
      const t2 = valueOf(e, "length");
      for (let t3 = 0; t3 < n.length; t3++) rawThin(n[t3]), write(e, t3, n[t3]);
      for (let i2 = n.length; i2 < t2; i2++) write(e, i2, ABSENT);
      write(e, "length", n.length);
    } else {
      for (const t2 of keysOf(e)) if (!hasOwn.call(n, t2)) write(e, t2, ABSENT);
      for (const t2 of ownOf(n)) rawThin(n[t2]), write(e, t2, n[t2]);
    }
    return;
  }
  const l = e.rr?.map ?? targets;
  if (e.r) {
    const i2 = curOf(e, "length");
    const r2 = sentFor, o2 = sentSet;
    const u2 = bumpFor, f2 = bumped;
    if (e.rr === null) bumpFor = e, bumped = false;
    let s = null;
    let c = null;
    let a = null;
    let d = null;
    for (let r3 = 0; r3 < n.length; r3++) {
      const o3 = n[r3];
      let u3 = r3 >= i2 ? ABSENT : d !== null ? d[r3] : void 0;
      if (r3 < i2 && d === null) u3 = !e.w && e.c === null && (u3 = e.v[r3]) !== void 0 ? u3 : curOf(e, r3);
      let f3 = r3 < i2 ? u3 : void 0;
      if (f3 === o3 && (typeof o3 !== "object" || o3 === null || !l.get(o3)?.w)) continue;
      if (kept(e, n, l, f3, o3)) continue;
      const O = t !== null && isWrappable(o3) ? t(o3) : void 0;
      if (O !== void 0 && (a !== null && r3 < i2 ? a[r3] : keyOf(l, t, f3)) !== O) {
        if (s === null) {
          s = /* @__PURE__ */ new Map();
          a = [];
          d = [];
          for (let n2 = r3; n2 < i2; n2++) {
            const i3 = d[n2] = n2 === r3 ? u3 : curOf(e, n2);
            const o4 = keyOf(l, t, i3);
            a[n2] = o4;
            if (o4 !== void 0 && !s.has(o4)) s.set(o4, i3);
          }
          if (e.l) c = L.made(e, s, (e2) => keyOf(l, t, e2));
          if (guessed !== null && e.rr?.opt && famGuessing(e.rr)) {
            for (const n2 of e.rr.live) if (n2 !== e && hasGuess(n2)) {
              const e2 = keyOf(l, t, n2.v);
              if (e2 !== void 0 && !s.has(e2)) s.set(e2, n2.v);
            }
          }
        }
        f3 = s.get(O);
      }
      const h = holdIn;
      if (c?.has(f3)) holdIn = L.hold(e);
      const E = merge2(e, n, l, t, f3, o3, O !== void 0);
      holdIn = h;
      if (e.rr !== null) write(e, r3, E);
      else if (!Object.is(u3, E)) write(e, r3, E, u3);
    }
    sentFor = r2, sentSet = o2;
    for (let t2 = n.length; t2 < i2; t2++) write(e, t2, ABSENT);
    if (bumpFor === e) {
      const n2 = bumped;
      bumpFor = u2, bumped = f2;
      if (n2 && e.k !== null) put(e, e.k, (e2) => e2 + 1);
    }
    write(e, "length", n.length);
    return;
  }
  if (e.c !== null) {
    for (const t2 of keysOf(e)) if (!hasOwn.call(n, t2)) write(e, t2, ABSENT);
  } else {
    for (const t3 of e.mk ??= ownOf(e.v)) if (!hasOwn.call(n, t3)) write(e, t3, ABSENT);
    const t2 = e.n;
    if (t2 !== null && e.x) {
      for (const i2 of Reflect.ownKeys(t2)) if (!hasOwn.call(e.v, i2) && !hasOwn.call(n, i2)) write(e, i2, ABSENT);
    }
  }
  const o = ownOf(n);
  const u = Object.keys(n).length !== o.length;
  for (const i2 of o) {
    const r2 = curOf(e, i2);
    const o2 = n[i2];
    if (u && !propertyIsEnumerable.call(n, i2)) {
      if (!(r2 instanceof Box && !r2.d.enumerable && Object.is(r2.d.value, o2))) write(e, i2, new Box({
        value: o2,
        writable: true,
        enumerable: false,
        configurable: true
      }));
    } else if (typeof o2 !== "object" || o2 === null) {
      if (r2 !== o2) write(e, i2, o2, e.rr === null ? r2 : write);
    } else if (r2 !== o2 || l.get(o2)?.w) {
      const u2 = merge2(e, n, l, t, r2 === ABSENT ? void 0 : r2, o2);
      if (e.rr !== null) write(e, i2, u2);
      else if (!Object.is(r2, u2)) write(e, i2, u2, r2);
    }
  }
  const f = protoOf(n);
  if (e.c === null && f !== protoNow(e)) put(e, protoNode(e), () => f), e.w = true;
}

// node_modules/@solidjs/signals/dist/prod/store/thinProjection.js
var thinAsk = null;
var protoOf2 = Object.getPrototypeOf;
function wrapDraft(e, t, n, r, o, i) {
  const mutate = (e2) => {
    if (!t()) return true;
    setWriteOverride(true);
    const r2 = question;
    if (i !== void 0) setQuestion(i());
    try {
      n ? n(e2) : e2();
    } finally {
      setWriteOverride(false);
      setQuestion(r2);
    }
    if (o) o();
    return true;
  };
  const read3 = (e2) => {
    setWriteOverride(true);
    try {
      return e2();
    } finally {
      setWriteOverride(false);
    }
  };
  const s = {
    get(s2, l) {
      const a = read3(() => e[l]);
      return !r && l !== $THIN && isWrappable(a) ? wrapDraft(a, t, n, false, o, i) : a;
    },
    has: (t2, n2) => read3(() => n2 in e),
    set: (t2, n2, r2) => mutate(() => {
      e[n2] = r2;
    }),
    deleteProperty: (t2, n2) => mutate(() => {
      delete e[n2];
    }),
    ownKeys: () => read3(() => Reflect.ownKeys(e)),
    getPrototypeOf: () => protoOf2(e),
    getOwnPropertyDescriptor(t2, n2) {
      const r2 = read3(() => Reflect.getOwnPropertyDescriptor(e, n2));
      if (r2) {
        r2.configurable = n2 !== "length" || !Array.isArray(t2);
        if (!r2.configurable) r2.writable = true;
      }
      return r2;
    },
    defineProperty: (t2, n2, r2) => mutate(() => {
      Reflect.defineProperty(e, n2, r2);
    })
  };
  return new Proxy(Array.isArray(e) ? [] : {}, s);
}
function cloneState(e, t) {
  return t ? Array.isArray(e) ? e.slice() : {
    ...e
  } : JSON.parse(JSON.stringify(e));
}
function wakeFamily(e) {
  const t = e.node;
  const n = new NotReadyError(t);
  e.Tt = true;
  const r = thinAsk?.(e);
  forEachFamilyNode(e, (e2) => {
    if (e2.o === null || r?.(e2)) return;
    addPendingSource(e2, t);
    propagateStatus(e2, STATUS_PENDING, n);
  });
}
function errorFamily(e, t) {
  forEachFamilyNode(e, (e2) => {
    if (e2.o === null) return;
    forEachDependent(e2, (e3) => {
      e3.m & STATUS_ERROR && e3.T.U === t || enqueueSub(e3);
    });
  });
  schedule();
}
function settleFamily(e) {
  if (!e.Tt) return;
  e.Tt = false;
  const t = e.node;
  forEachFamilyNode(e, (e2) => {
    if (e2.o !== null) settlePendingSource(e2, t);
  });
  insertSubs(t);
}
function familyStatus(e, t) {
  if (e & STATUS_PENDING) wakeFamily(this);
  else if (!e) settleFamily(this);
  else if (e & STATUS_ERROR) errorFamily(this, t);
}
var Live = class extends Set {
  get size() {
    const read3 = (e) => e?.o != null;
    for (const e of this) if (read3(e.k) || [e.n, e.h].some((e2) => e2 && Object.values(e2).some(read3))) return 1;
    return 0;
  }
};
function forEachFamilyNode(e, t) {
  for (const n of e.live) {
    const e2 = n.n;
    if (e2 !== null) for (const n2 of Reflect.ownKeys(e2)) t(e2[n2]);
    const r = n.h;
    if (r !== null) for (const e3 of Reflect.ownKeys(r)) t(r[e3]);
    if (n.k !== null) t(n.k);
  }
}
function runProjectionComputed(e, t, n, r, o) {
  const i = getOwner();
  const s = e[$THIN];
  const l = s.rr;
  const a = l.run = (l.run || 0) + 1;
  if (observeFlightHook && (l.Tt || l.w)) {
    l.w = 0;
    i.l &= ~CONFIG_VERDICT;
    if (passLane?._parent.Pe === passLane) setPassLane(null);
  }
  let c;
  const u = i.Ie ? cloneState(s.v, s.s) : null;
  const asking = () => question || (i.T !== null && i.T.Ee !== null ? i.T.ce : 0);
  const f = wrapDraft(
    e,
    () => l.run === a && !isDisposed(i),
    o,
    s.s,
    // A write after the run returned (a continuation, a callback) arms the
    // drain itself when no landing will.
    () => {
      if (!(i.m & STATUS_PENDING) && !i.Ie) schedule();
    },
    asking
  );
  const S = a === 1;
  const pass = () => thinSetter(f, (n2) => {
    c = t(u ?? n2);
    const commit = (t2, o3 = 1) => {
      if (u && (t2 === void 0 || t2 === u)) t2 = cloneState(u, s.s);
      if (t2 !== n2 && t2 !== void 0) {
        const write2 = () => {
          const n3 = question;
          setQuestion(asking());
          try {
            thinSetter(e, (e2) => (Array.isArray(t2) && !isThin(t2) && thinListRoot(e2), thinReconcile(e2, t2, l.key ?? null)), false);
          } finally {
            setQuestion(n3);
          }
        };
        r ? r(write2, t2) : write2();
      }
      if ((!S || !(i.m & STATUS_UNINITIALIZED)) && !(laneServedHook && i.m & STATUS_PENDING && laneServedHook(i, null, true))) settleFamily(l);
      if (o3) insertSubs(i);
    };
    const land2 = (e2, t2, n3) => landBySetter(i, e2, commit, t2, n3);
    const o2 = handleAsync(i, c, land2, (e2, t2) => {
      if (S && i.m & STATUS_UNINITIALIZED) return;
      if (t2) wakeFamily(l);
      else errorFamily(l, e2);
    });
    if (!i.Ie) commit(o2, i.m & (STATUS_PENDING | STATUS_ERROR));
  }, false);
  try {
    S ? thinRunDirect(pass) : pass();
  } catch (e2) {
    if (!S) e2 instanceof NotReadyError ? wakeFamily(l) : errorFamily(l, e2);
    throw e2;
  }
  if (i.m & STATUS_PENDING && i.T.Ee !== null && !i.Ie && !S) wakeFamily(l);
  return i;
}
function createProjectionInternal(e, t, n, r) {
  t ||= {};
  let o = null;
  if (isThin(t)) {
    o = t;
    const e2 = t[$THIN].v;
    t = Array.isArray(e2) ? [] : Object.create(Object.getPrototypeOf(e2));
  }
  const i = n?.key === void 0 ? "id" : n.key;
  const s = {
    map: /* @__PURE__ */ new WeakMap(),
    node: null,
    live: new Live(),
    st: familyStatus,
    It: !!n?.shallow,
    opt: r,
    // The row key, for a child paired after the adoption (store.ts
    // `adoptChild`, #3712) as the adoption pairs them.
    key: typeof i === "function" ? i : i === null ? null : (e2) => isWrappable(e2) ? e2[i] : void 0
  };
  const l = thinWrap(t, s);
  if (o !== null) thinChain(l, o);
  if (s.It) {
    l[$THIN].s = true;
    markRawIngest(t);
  }
  let a;
  if (n?.seedLoadingValue) a = {
    loadingValue: void 0
  };
  if (e) {
    const t2 = computed(() => {
      if (!s.node) s.node = getOwner();
      runProjectionComputed(l, e);
    }, a);
    t2.l &= ~CONFIG_AUTO_DISPOSE;
    s.node = t2;
    t2.rr = s;
  }
  return l;
}
function createThinStoreDerived(e, t, n) {
  const r = createProjectionInternal(e, t, n);
  r[$THIN].rr.ow = true;
  return [r, (e2) => thinSetter(r, e2)];
}
GlobalQueue.k = (e) => (e.O?.rr?.node?.m & STATUS_PENDING) !== 0;

// node_modules/@solidjs/signals/dist/prod/store/index.js
function createStore(e, t, r) {
  if (typeof e === "function") {
    return createThinStoreDerived(e, t, r);
  }
  return createThinStore(e, t?.shallow);
}

// node_modules/@solidjs/signals/dist/prod/flatten.js
function flatten(r, t) {
  if (typeof r === "function" && !r.length) {
    if (t?.doNotUnwrap) return r;
    do {
      r = r();
    } while (typeof r === "function" && !r.length);
  }
  if (t?.skipNonRendered && (r == null || r === true || r === false || r === "")) return;
  if (Array.isArray(r)) {
    let e = [];
    if (flattenArray(r, e, t)) {
      return () => {
        let r2 = [];
        flattenArray(e, r2, {
          ...t,
          doNotUnwrap: false
        });
        return r2;
      };
    }
    return e;
  }
  return r;
}
function flattenArray(r, t = [], e) {
  let o = null;
  let f = false;
  for (let n = 0; n < r.length; n++) {
    try {
      let o2 = r[n];
      if (typeof o2 === "function" && !o2.length) {
        if (e?.doNotUnwrap) {
          t.push(o2);
          f = true;
          continue;
        }
        do {
          o2 = o2();
        } while (typeof o2 === "function" && !o2.length);
      }
      if (Array.isArray(o2)) {
        f = flattenArray(o2, t, e) || f;
      } else if (e?.skipNonRendered && (o2 == null || o2 === true || o2 === false || o2 === "")) {
      } else t.push(o2);
    } catch (r2) {
      if (!(r2 instanceof NotReadyError)) throw r2;
      o = r2;
    }
  }
  if (o) throw o;
  return f;
}

// node_modules/@solidjs/signals/dist/prod/boundaries.js
var BOUNDARY = /* @__PURE__ */ Symbol("");
var REVEAL = /* @__PURE__ */ Symbol("");
var revealHooks = null;
function setRevealHooks(e) {
  revealHooks = e;
}
var collecting = /* @__PURE__ */ new Set();
var boundaryOf = (e) => e.A[BOUNDARY];
var behindError = (e) => !!e && (e.i === STATUS_ERROR && e.L || behindError(e._parent));
var isCollecting = (e) => e.i === STATUS_ERROR || !e.D || e.h || behindError(e._parent);
var freshAbove = (e) => !!e && (e.i & STATUS_PENDING ? isCollecting(e) : freshAbove(e._parent));
var erroredOf = (e) => e && e.i !== STATUS_ERROR ? erroredOf(e._parent) : e;
var keeps = (e, r) => STATUS_PENDING | ((e.i === STATUS_ERROR ? erroredOf(r.A?.[BOUNDARY]) === e : r.A?.[BOUNDARY] === e && behindError(e._parent)) ? STATUS_ERROR : 0);
function record(e, r, n = r) {
  e.F.set(r, n);
  collecting.add(e);
}
function caught(e, r, n, o = r) {
  if (e.i === STATUS_ERROR) {
    const t = laneStageHook ? passLane ?? (r.T?.Re?.P ? txOf(r) : null) : null;
    if (laneStageHook && !e.L) e.P = t;
    n ??= r.T?.U;
    o = n?.source ?? r;
    if (o.R & REACTIVE_DISPOSED) o = r;
    const l = unwrapStatusError(n);
    if (laneStageHook && t) laneStageHook(e.U, t, true, false);
    setSignal(e.U, l);
    reportClientError(l, e.H, o);
  } else e.D = false;
  record(e, r, o);
  if (e.h) flip(e);
  if (!e.L) redraw(e);
  if (revealHooks && e.v !== null) revealHooks.V(e.v);
}
function flip(e) {
  e.D = false;
  e.P = e.B;
  const r = e.j;
  if (!e.P && r.l & CONFIG_HELD && txOf(r) !== flushTransaction) unhold(r);
  if (laneStageHook && e.P !== null && e.j !== null) laneStageHook(e.j, e.P, true, false);
}
function redraw(e) {
  if (e.j !== null && !(e.j.R & (REACTIVE_DISPOSED | REACTIVE_ZOMBIE))) {
    enqueueSub(e.j);
    schedule();
  }
}
function catchStatus(e, r, n) {
  if (r === 0) {
    if (collecting.size) {
      for (let r2 = boundaryOf(e); r2; r2 = r2._parent) if (!(r2.F.get(e)?.m & keeps(r2, e)) && r2.F.delete(e) && !prune(r2, 0)) {
        if (r2.L) redraw(r2);
        if (revealHooks && r2.v !== null) revealHooks.V(r2.v);
      }
    }
    return false;
  }
  for (let o = boundaryOf(e); o; o = o._parent) {
    if (!(o.i & r)) {
      if (o.L && o.i > r) record(o, e);
      continue;
    }
    if (isCollecting(o)) {
      caught(o, e, n);
      return o.h ? CAUGHT_REARMED : true;
    }
    record(o, e);
  }
  return false;
}
function armedOver(e) {
  for (let r = boundaryOf(e); r; r = r._parent) if (r.i & STATUS_PENDING && isCollecting(r)) return r.h;
}
function hiddenBy(e, r) {
  for (let r2 = boundaryOf(e); r2; r2 = r2._parent) if (r2.L) return r2;
  let n, o = e.o;
  if (r || e.l & CONFIG_REDERIVE) for (r ||= /* @__PURE__ */ new Set(), n = e.i != EFFECT_RENDER; o && (n = r.size == r.add(o.u).size || hiddenBy(o.u, r)); ) o = o.t;
  return n;
}
function heldRun(e) {
  const r = hiddenBy(e);
  if (r === void 0 || r.j.l & (laneStageHook ? CONFIG_HELD | CONFIG_OVERRIDE : CONFIG_HELD)) return false;
  (r.M ??= /* @__PURE__ */ new Set()).add(e);
  return true;
}
function release2(e) {
  if (e.M === null) return;
  for (const r of e.M) {
    const e2 = r.i;
    globalQueue.enqueue(e2 === EFFECT_TRACKED ? EFFECT_USER : e2, e2 === EFFECT_TRACKED ? r.Z : r.W ??= GlobalQueue.q.bind(null, r));
  }
  e.M = null;
}
function caughtBelow(e, r, n) {
  if (!(n.m & (STATUS_ERROR | STATUS_PENDING) || r.m & STATUS_ERROR)) {
    for (let n2 = boundaryOf(r); n2 && n2 !== e; n2 = n2._parent) if (n2.i & STATUS_PENDING && isCollecting(n2)) return !(n2.j.l & CONFIG_HELD);
  }
  return false;
}
function reads(e, r, n) {
  for (let o = e.C, t; o; o = o.G) if ((t = o.S) === r || (n ||= /* @__PURE__ */ new Set()).size < n.add(t).size && reads(t, r, n)) return 1;
}
function prune(e, r) {
  const n = e.i | STATUS_PENDING;
  for (const [o, t] of e.F) {
    if (!((o.R | t.R) & REACTIVE_DISPOSED)) {
      const l = keeps(e, o);
      if ((o.m & l || t.m & l && reads(o, t)) && !(n & STATUS_ERROR && caughtBelow(e, o, t)) || n & STATUS_ERROR && t.l & CONFIG_STAGED_ERROR || o.l & CONFIG_VERDICT && o.R & REACTIVE_IN_HEAP) {
        if (r === 0) break;
        continue;
      }
      if ((t !== e.K || e.h) && (t.l & (CONFIG_HELD | CONFIG_OVERRIDE)) === CONFIG_HELD) {
        if (!r || !e.D) continue;
        joinFuture(txOf(t));
      }
    }
    e.F.delete(o);
  }
  return e.F.size;
}
function ready(e) {
  return e.D || !(e.K.m & STATUS_PENDING) && !(e.K.l & CONFIG_HELD && (e.j === null || e.j.m & STATUS_UNINITIALIZED)) && prune(e) === 0;
}
function boundarySeam() {
  for (const e of collecting) {
    const r = e.j.R;
    if (r & REACTIVE_DISPOSED) {
      collecting.delete(e);
      continue;
    }
    if (r & REACTIVE_ZOMBIE) continue;
    if (!e.D) {
      for (const [r2] of e.F) for (const n2 of r2.m & STATUS_PENDING ? r2.T?.se || [] : [r2]) if (!(n2.l & CONFIG_HELD)) for (let o = n2.C; o; o = o.G) {
        const t = o.S;
        if (t.l & CONFIG_HELD && (n2 === r2 || !txOf(t).tt)) record(e, t);
      }
    }
    prune(e);
    const n = e.j;
    if (e.i & STATUS_PENDING && !e.D && n.l & CONFIG_HELD && [...e.F].every(([, e2]) => !(e2.m & STATUS_PENDING) && e2.l & CONFIG_HELD && txOf(e2) === txOf(n))) {
      e.F.clear();
      e.D = true;
    }
    e.h = false;
    if (e.F.size === 0) {
      collecting.delete(e);
      if (e.L) redraw(e);
      if (revealHooks && e.v !== null) revealHooks.V(e.v);
    }
  }
}
function arm(e) {
  if (!e.D) {
    if (e.L && e.P === null && e.B === null && passLane !== null) {
      e.B = passLane;
      flip(e);
      redraw(e);
    }
    return;
  }
  e.h = true;
  e.j.l &= ~CONFIG_FRAME;
  let r = passLane;
  if (r === null && globalQueue.Y && getOwner().l & CONFIG_VERDICT) {
    joinFuture(null);
    r = GlobalQueue.J(flushTransaction);
  }
  e.B = r;
  collecting.add(e);
  const n = e.F.size;
  heldUnder(e.H, flushTransaction, (r2) => record(e, r2));
  for (const [r2] of e.F) {
    if (e.F.size !== n || r2.m & STATUS_PENDING && !(r2.R & REACTIVE_DISPOSED)) {
      for (let r3 = e._parent; r3 !== null; r3 = r3._parent)
        if (r3.i & STATUS_PENDING) for (const [n2] of e.F) r3.F.delete(n2);
      flip(e);
      redraw(e);
      return;
    }
  }
}
function reset(e) {
  for (const r of new Set(e.F.values())) if (r.X !== void 0 && !(r.R & REACTIVE_DISPOSED)) recompute(r);
  schedule();
}
function createBoundary(e, r, n, o) {
  const t = createOwner();
  const l = {
    i: e,
    _parent: boundaryOf(t) ?? null,
    H: t,
    K: null,
    j: null,
    F: /* @__PURE__ */ new Map(),
    // Loading only: an error boundary has no first-content wait (`prune`).
    D: e === STATUS_ERROR,
    h: false,
    B: null,
    P: null,
    L: false,
    M: null,
    v: null,
    $: false,
    ee: false,
    U: e === STATUS_ERROR ? signal(void 0, ERROR_SIGNAL) : null,
    ne: n,
    re: null
  };
  const a = e === STATUS_PENDING ? t.A[REVEAL] : null;
  if (getOwner()) cleanup(() => {
    collecting.delete(l);
    if (revealHooks && a) revealHooks.oe(a, l);
  });
  if (o) {
    let e2 = false;
    runWithOwner(t, () => computed(() => {
      try {
        const r2 = o();
        if (false) ;
      } catch (e3) {
        if (false) ;
        if (!(e3 instanceof NotReadyError)) {
          if (!globalQueue.notify(getOwner(), STATUS_ERROR, STATUS_ERROR, e3)) {
            if (false) ;
            else haltReactivity(e3);
            throw e3;
          }
          return;
        }
      }
      if (e2) arm(l);
      else e2 = true;
    })).l |= CONFIG_REDERIVE;
  }
  const s = {
    ...t.A,
    [BOUNDARY]: l
  };
  if (revealHooks !== null) s[REVEAL] = null;
  t.A = s;
  const i = runWithOwner(t, () => {
    const e2 = false ? computed(r, {
      name: "children"
    }) : computed(r);
    return false ? computed(() => flatten(read(e2)), {
      name: "boundary"
    }) : computed(() => flatten(read(e2)));
  });
  l.K = i;
  if (revealHooks && a) revealHooks.te(a, l);
  const u = computed(
    () => {
      const r2 = getOwner();
      if (laneStageHook && l.i === STATUS_ERROR) {
        if (l.L && r2.l & CONFIG_OVERRIDE) l.P ??= txOf(r2);
        if (l.P !== null) {
          setPassLane(l.P);
          r2.R |= REACTIVE_LANE_READ;
          l.P = null;
        }
      }
      if (!l.h && !(r2.l & CONFIG_HELD)) r2.l |= CONFIG_FRAME;
      if (l.$) {
        link(i, r2);
        if (revealHooks && l.v !== null) revealHooks.V(l.v);
        if (l.$) {
          if (l.ee) {
            l.L = true;
            return void 0;
          }
          return fallback(l);
        }
      }
      const n2 = laneStageHook && !l.D && r2.l & CONFIG_HELD && r2.le !== l.re?.le;
      const o2 = i.m & (STATUS_PENDING | STATUS_ERROR);
      if (o2 !== 0) {
        link(i, r2);
        if (o2 & e) {
          if (isCollecting(l)) {
            caught(l, i, void 0);
            return fallback(l);
          }
          record(l, i);
        }
        if (e === STATUS_ERROR && l.L && !freshAbove(l)) return fallback(l);
        throw i.T.U;
      }
      if (isCollecting(l)) {
        if (l.F.size !== 0 && r2.m & STATUS_UNINITIALIZED && !(r2.l & CONFIG_HELD)) return fallback(l);
        if (prune(l, true) !== 0 && !n2) return fallback(l);
      }
      let t2;
      try {
        t2 = read(i);
        if (l.U) untrack(() => isThenable(t2));
      } catch (r3) {
        if (r3 instanceof NotReadyError ? e === STATUS_PENDING : e === STATUS_ERROR) {
          if (isCollecting(l)) {
            caught(l, i, r3);
            return fallback(l);
          }
          record(l, i);
        }
        throw r3;
      }
      if (isCollecting(l)) {
        if (i.m & e & STATUS_PENDING) caught(l, i);
        if (l.F.size !== 0) return n2 && passLane ? t2 : fallback(l);
      }
      l.D = true;
      if (l.L && swapHook) swapHook();
      l.L = false;
      const a2 = l.re;
      const drop = () => {
        if (!l.L && l.re === a2) {
          if (a2.m & STATUS_ERROR) schedule();
          dispose(a2);
          l.re = null;
        }
      };
      if (a2 !== null) l.j.le !== a2.le ? drop() : globalQueue.enqueue(EFFECT_RENDER, drop);
      release2(l);
      if (revealHooks && l.v !== null) {
        const e2 = l.v;
        l.v = null;
        revealHooks.V(e2);
      }
      return t2;
    },
    // Boundary structure, not a user source: its value is fallback-or-content
    // and legitimately swaps mid-hydration (resume), so it must never be
    // frozen by snapshot capture.
    {
      ae: true
    }
  );
  u.l |= CONFIG_REDERIVE;
  i.l |= CONFIG_FRAME;
  l.j = u;
  return accessor(u);
}
function fallback(e) {
  const r = getOwner();
  if (e.P !== null) {
    setPassLane(e.P);
    r.R |= REACTIVE_LANE_READ;
    e.P = null;
  }
  if (!e.L && swapHook) swapHook();
  e.L = true;
  if (e.re === null) e.re = runWithOwner(r._parent, () => computed(() => e.ne(e), {
    id: r.id,
    lazy: 1
  }));
  const n = passLane;
  const o = r.R;
  const t = read(e.re);
  setPassLane(n);
  r.R ^= (r.R ^ o) & (REACTIVE_PROBED | REACTIVE_LANE_READ);
  return t;
}
var ERROR_SIGNAL = {
  ownedWrite: true,
  ae: true
};
function createLoadingBoundary(e, r, n) {
  return createBoundary(STATUS_PENDING, e, () => r(), n?.on);
}
function createErrorBoundary(e, r) {
  return createBoundary(STATUS_ERROR, e, (e2) => r(accessor(e2.U), () => reset(e2)));
}
installBoundaryHooks(catchStatus, (e, r) => !r && (e.m & STATUS_UNINITIALIZED ? catchStatus(e, STATUS_PENDING) : armedOver(e)), hiddenBy, boundarySeam, heldRun);

// node_modules/@solidjs/signals/dist/prod/reveal.js
var FALSE_ACCESSOR = () => false;
var SEQUENTIAL_ACCESSOR = () => "sequential";
var isController = (t) => t instanceof RevealController;
var slotReady = (t) => isController(t) ? t.St() : ready(t);
var slotMinReady = (t) => isController(t) ? t.Rt() : ready(t);
function setSlotState(t, e, s, r) {
  if (isController(t)) {
    t.$ = s;
    t.ee = r;
    t._t();
    if (!s && t.Ct && t._parent === e) t._parent = null;
    return;
  }
  if (t.$ !== s || t.ee !== r) {
    t.$ = s;
    t.ee = r;
    redraw(t);
  }
}
var RevealController = class {
  yt;
  At;
  kt = [];
  /** The controller gating this one, until it releases this one. */
  _parent = null;
  /** The state a parent forces on this whole group. */
  $ = false;
  ee = false;
  Ct = true;
  vt = true;
  gt = false;
  qt = true;
  constructor(t, e) {
    this.yt = t;
    this.At = e;
  }
  /** A slot that has left this controller's ownership: a boundary that has
   * shown content, a nested group that is ready. Shown is shown — it counts
   * as ready whatever happens to it later (a re-arm gates nobody else). */
  Lt(t) {
    return (isController(t) ? t._parent : t.v) !== this;
  }
  /** The slots this controller still owns, in registration order — the
   * ones the order's state is forced on. */
  Mt(t) {
    for (let e = 0; e < this.kt.length; e++) {
      const s = this.kt[e];
      if (!this.Lt(s) && t(s) === false) return false;
    }
    return true;
  }
  /** Readiness is judged over every slot, done ones as ready. */
  St() {
    for (let t = 0; t < this.kt.length; t++) {
      const e = this.kt[t];
      if (!this.Lt(e) && !slotReady(e)) return false;
    }
    return true;
  }
  /** Something visible to show under its own order — what an enclosing
   * `together` waits for: `together` — every slot minimally ready;
   * `sequential` — the first slot; `natural` — any. */
  Rt() {
    const t = untrack(this.yt);
    const e = this.kt;
    if (e.length === 0) return true;
    if (t === "sequential") return this.Lt(e[0]) || slotMinReady(e[0]);
    for (let s = 0; s < e.length; s++) {
      const r = this.Lt(e[s]) || slotMinReady(e[s]);
      if (t === "natural" ? r : !r) return t === "natural";
    }
    return t !== "natural";
  }
  te(t) {
    if (this.kt.includes(t)) return;
    this.kt.push(t);
    const e = untrack(this.yt) === "sequential" && !!untrack(this.At);
    if (isController(t)) {
      t._parent = this;
      t.$ = true;
      t.ee = e;
      t._t();
    } else {
      t.v = this;
      t.$ = true;
      t.ee = e;
    }
    untrack(() => this._t());
  }
  oe(t) {
    const e = this.kt.indexOf(t);
    if (e >= 0) this.kt.splice(e, 1);
    untrack(() => this._t());
  }
  /** Apply the order to the owned slots — or, gated by a parent, its state
   * to all of them. */
  _t() {
    if (this.gt) return;
    this.gt = true;
    const t = this.Ct;
    const e = this.vt;
    try {
      const t2 = untrack(this.yt);
      const e2 = t2 === "sequential" && !!untrack(this.At);
      if (this.$) {
        this.Mt((t3) => setSlotState(t3, this, true, this.ee));
      } else if (t2 === "natural") {
        this.Mt((t3) => {
          if (isController(t3)) setSlotState(t3, this, false, false);
          else setSlotState(t3, this, !ready(t3), false);
        });
      } else if (t2 === "together") {
        const t3 = !this.qt && this.Mt(slotMinReady);
        this.Mt((e3) => setSlotState(e3, this, !t3, this.qt));
      } else {
        let t3 = false;
        this.Mt((s) => {
          if (t3) return setSlotState(s, this, true, e2);
          if (slotReady(s)) return setSlotState(s, this, false, false);
          t3 = true;
          setSlotState(s, this, isController(s) ? false : true, false);
        });
      }
    } finally {
      this.Ct = this.St();
      this.vt = this.Rt();
      this.gt = false;
    }
    if (this._parent !== null && (t !== this.Ct || e !== this.vt)) this._parent._t();
  }
};
function createRevealOrder(t, e) {
  const s = createOwner();
  const r = s.A[REVEAL];
  const i = new RevealController(e?.order || SEQUENTIAL_ACCESSOR, e?.collapsed || FALSE_ACCESSOR);
  s.A = {
    ...s.A,
    [REVEAL]: i
  };
  return runWithOwner(s, () => {
    const e2 = t();
    i.qt = false;
    const s2 = computed(() => {
      i.yt();
      i.At();
      i._t();
    });
    if (false) ;
    if (r) {
      r.te(i);
      cleanup(() => r.oe(i));
    }
    return e2;
  });
}
setRevealHooks({
  te: (t, e) => t.te(e),
  oe: (t, e) => t.oe(e),
  V: (t) => t._t()
});

// node_modules/@solidjs/signals/dist/prod/store/utils.js
function trueFn() {
  return true;
}
var SOURCE_PLAIN = 0;
var SOURCE_OMIT = 1;
var SOURCE_PROXY = 2;
var SOURCE_MEMO = 3;
var SOURCE_MERGE = 4;
var EMPTY = Object.freeze({});
function leafOf(e, n) {
  return n === SOURCE_MEMO ? (e = e()) || EMPTY : e;
}
var OmitView = class {
  source;
  kind;
  hidden;
  /** see `MergeView.table` */
  table = 0;
  /** see `tableOwnKeys` / `tableDescriptor` */
  keys = void 0;
  descs = void 0;
  constructor(e, n, t) {
    this.source = e;
    this.kind = n;
    this.hidden = t;
  }
};
function isHidden(e, n) {
  const t = e.hidden;
  return typeof t === "function" ? t(n) : t.includes(n);
}
function viewSource(e) {
  return leafOf(e.source, e.kind);
}
function recordOf(e) {
  return e[$RECORD];
}
function leafKeys(e, n) {
  if (n === SOURCE_PLAIN) return Object.keys(e);
  if (n === SOURCE_PROXY || e[$PROXY] === e) {
    const n2 = e[$THIN];
    return n2?.p === e ? storeKeys(n2) : Reflect.ownKeys(e);
  }
  return Object.keys(e);
}
function sourceKeys(e, n) {
  if (n === SOURCE_OMIT) {
    if (e.kind === SOURCE_MERGE) return mergeKeysOf(e.source, false, e);
    const n2 = leafKeys(viewSource(e), e.kind);
    const t = [];
    for (let r = 0; r < n2.length; r++) if (!isHidden(e, n2[r])) t.push(n2[r]);
    return t;
  }
  return leafKeys(leafOf(e, n), n);
}
function sourceHas(e, n, t) {
  if (n === SOURCE_OMIT) {
    if (isHidden(e, t)) return false;
    return e.kind === SOURCE_MERGE ? mergeHas(e.source, t) : t in viewSource(e);
  }
  return t in leafOf(e, n);
}
function sourceGet(e, n, t) {
  if (n === SOURCE_OMIT) {
    if (isHidden(e, t)) return void 0;
    return e.kind === SOURCE_MERGE ? mergeGet(e.source, t) : viewSource(e)[t];
  }
  return leafOf(e, n)[t];
}
function entryHasStaticKeys(e, n) {
  if (n === SOURCE_PLAIN) return true;
  if (n !== SOURCE_OMIT) return false;
  if (e.kind === SOURCE_PLAIN) return true;
  return e.kind === SOURCE_MERGE && mergeHasStaticKeys(e.source);
}
function mergeHasStaticKeys(e) {
  const n = e.sources, t = e.kinds;
  for (let e2 = 0; e2 < n.length; e2++) if (!entryHasStaticKeys(n[e2], t[e2])) return false;
  return true;
}
function hasStaticKeys(e) {
  if (!($PROXY in e)) return true;
  const n = recordOf(e);
  if (n instanceof MergeView) return mergeHasStaticKeys(n);
  return n !== void 0 && entryHasStaticKeys(n, SOURCE_OMIT);
}
function accessorDescriptor(e, n = true) {
  return {
    configurable: true,
    enumerable: n,
    get: e,
    set: trueFn
  };
}
function sourceDescriptor(e, n, t, r = false) {
  if (n === SOURCE_OMIT) {
    if (isHidden(e, t)) return void 0;
    return sourceDescriptor(e.source, e.kind, t, r);
  }
  if (n === SOURCE_MERGE) return mergeDescriptor(e, t);
  if (n === SOURCE_MEMO) {
    return r || t in leafOf(e, n) ? accessorDescriptor(() => leafOf(e, n)[t]) : void 0;
  }
  if (n === SOURCE_PROXY) {
    if (recordOf(e) !== void 0) return Reflect.getOwnPropertyDescriptor(e, t);
    return r || t in e ? accessorDescriptor(() => e[t]) : void 0;
  }
  const i = Reflect.getOwnPropertyDescriptor(e, t);
  if (i === void 0) return void 0;
  if (i.get !== void 0 || i.set !== void 0) return accessorDescriptor(() => e[t], i.enumerable);
  if (i.configurable) return i;
  return {
    configurable: true,
    enumerable: i.enumerable,
    writable: true,
    value: i.value
  };
}
var MergeView = class {
  sources;
  kinds;
  /** key → the plain leaf that owns it (later sources win), built by an
   * enumeration or once the reads have paid for it (see `resolvedTable`)
   * when every leaf has static keys; `null` when one doesn't. Until then
   * the slot counts the per-key trap reads so far. One slot rather than a
   * counter field of its own: a view is built per source per component
   * layer, and each field initializer is a measurable share of a
   * constructor that small in the lower JIT tiers. */
  table = 0;
  /** see `tableOwnKeys` / `tableDescriptor` */
  keys = void 0;
  descs = void 0;
  constructor(e, n) {
    this.sources = e;
    this.kinds = n;
  }
};
function viewOf(e) {
  return e && $PROXY in e ? e[$RECORD] : void 0;
}
function resolvedTable(e) {
  if (!e || !($PROXY in e)) return void 0;
  const n = recordOf(e);
  if (n instanceof OmitView) return omitTable(n);
  return n === void 0 ? void 0 : mergeTable(n);
}
function mergeTable(e) {
  let n = e.table;
  if (typeof n !== "object") {
    const t = e.sources, r = e.kinds;
    for (let n2 = 0; n2 < t.length; n2++) {
      if (!entryHasStaticKeys(t[n2], r[n2])) {
        e.table = null;
        return void 0;
      }
    }
    n = /* @__PURE__ */ new Map();
    collectTable(n, e, void 0);
    e.table = n;
  }
  return n === null ? void 0 : n;
}
function collectTable(e, n, t) {
  const r = n.sources, i = n.kinds;
  for (let n2 = 0; n2 < r.length; n2++) {
    const f = r[n2];
    if (i[n2] === SOURCE_OMIT) {
      if (f.kind === SOURCE_MERGE) {
        if (t === void 0) t = [f];
        else t.push(f);
        collectTable(e, f.source, t);
        t.pop();
        continue;
      }
      const n3 = f.source;
      const r2 = Reflect.ownKeys(n3);
      for (let i2 = 0; i2 < r2.length; i2++) {
        const u = r2[i2];
        if (!isHidden(f, u) && !hiddenByAny(t, u)) tableSet(e, u, n3);
      }
    } else {
      const n3 = Reflect.ownKeys(f);
      for (let r2 = 0; r2 < n3.length; r2++) {
        const i2 = n3[r2];
        if (!hiddenByAny(t, i2)) tableSet(e, i2, f);
      }
    }
  }
}
function hiddenByAny(e, n) {
  if (e !== void 0) {
    for (let t = e.length - 1; t >= 0; t--) if (isHidden(e[t], n)) return true;
  }
  return false;
}
function tableSet(e, n, t) {
  if (e.has(n)) e.delete(n);
  e.set(n, t);
}
function omitTable(e) {
  let n = e.table;
  if (typeof n !== "object") {
    const t = e.source;
    if (e.kind === SOURCE_MERGE) {
      if (!mergeHasStaticKeys(t)) {
        e.table = null;
        return void 0;
      }
      n = /* @__PURE__ */ new Map();
      collectTable(n, t, [e]);
    } else if (e.kind === SOURCE_PLAIN) {
      n = /* @__PURE__ */ new Map();
      const r = Reflect.ownKeys(t);
      for (let i = 0; i < r.length; i++) {
        const f = r[i];
        if (!isHidden(e, f)) n.set(f, t);
      }
    } else {
      e.table = null;
      return void 0;
    }
    e.table = n;
  }
  return n === null ? void 0 : n;
}
var propertyIsEnumerable2 = Object.prototype.propertyIsEnumerable;
function tableOwnKeys(e, n) {
  let t = e.keys;
  if (t === void 0) {
    t = e.keys = [];
    for (const [e2, r] of n) if (propertyIsEnumerable2.call(r, e2)) t.push(e2);
  }
  return t;
}
function tableDescriptor(e, n, t) {
  const r = n.get(t);
  if (r === void 0) return void 0;
  let i = e.descs;
  if (i === void 0) i = e.descs = /* @__PURE__ */ new Map();
  let f = i.get(t);
  if (f === void 0) {
    f = sourceDescriptor(r, SOURCE_PLAIN, t);
    if (f === void 0) return void 0;
    i.set(t, f);
    return f;
  }
  if (f.get !== void 0) return f;
  return {
    configurable: true,
    enumerable: f.enumerable,
    writable: f.writable,
    value: r[t]
  };
}
var READS_FOR_TABLE = 16;
function mergeReadTable(e) {
  const n = e.table;
  if (typeof n === "object") return n === null ? void 0 : n;
  if (n + 1 < READS_FOR_TABLE) {
    e.table = n + 1;
    return void 0;
  }
  return mergeTable(e);
}
function tableOf(e) {
  const n = e.table;
  return typeof n === "object" && n !== null ? n : void 0;
}
var MISSING = /* @__PURE__ */ Symbol();
function mergeLookup(e, n) {
  const t = tableOf(e);
  if (t !== void 0) {
    const e2 = t.get(n);
    return e2 === void 0 ? MISSING : e2[n];
  }
  const r = e.sources, i = e.kinds;
  for (let e2 = r.length - 1; e2 >= 0; e2--) {
    const t2 = i[e2];
    if (t2 === SOURCE_PLAIN) {
      const t3 = r[e2];
      if (n in t3) return t3[n];
      continue;
    }
    if (t2 === SOURCE_OMIT) {
      const t3 = r[e2];
      if (isHidden(t3, n)) continue;
      if (t3.kind === SOURCE_MERGE) {
        const e3 = mergeLookup(t3.source, n);
        if (e3 !== MISSING) return e3;
        continue;
      }
      const i2 = viewSource(t3);
      if (n in i2) return i2[n];
    } else {
      const i2 = leafOf(r[e2], t2);
      if (n in i2) return i2[n];
    }
  }
  return MISSING;
}
function mergeGet(e, n) {
  const t = mergeLookup(e, n);
  return t === MISSING ? void 0 : t;
}
function mergeHas(e, n) {
  const t = tableOf(e);
  if (t !== void 0) return t.has(n);
  const r = e.sources, i = e.kinds;
  for (let e2 = r.length - 1; e2 >= 0; e2--) if (sourceHas(r[e2], i[e2], n)) return true;
  return false;
}
function mergeDescriptor(e, n) {
  const t = tableOf(e);
  if (t !== void 0) return tableDescriptor(e, t, n);
  const r = e.sources, i = e.kinds;
  for (let t2 = r.length - 1; t2 >= 0; t2--) {
    if (!sourceHas(r[t2], i[t2], n)) continue;
    return sourceDescriptor(r[t2], i[t2], n, true) ?? accessorDescriptor(() => mergeGet(e, n));
  }
  return void 0;
}
function mergeKeysOf(e, n, t) {
  const r = [];
  collectKeys(e, t === void 0 ? void 0 : [t], n, r, null);
  return r;
}
function collectKeys(e, n, t, r, i) {
  const f = e.sources, u = e.kinds;
  for (let e2 = 0; e2 < f.length; e2++) {
    let o = f[e2], c = u[e2];
    let s;
    if (c === SOURCE_OMIT) {
      if (o.kind === SOURCE_MERGE) {
        if (n === void 0) n = [o];
        else n.push(o);
        collectKeys(o.source, n, t, r, i);
        n.pop();
        continue;
      }
      s = o;
      c = o.kind;
      o = o.source;
    }
    o = leafOf(o, c);
    const d = t ? ownEnumerableKeys(o) : leafKeys(o, c);
    for (let e3 = 0; e3 < d.length; e3++) {
      const t2 = d[e3];
      if (s !== void 0 && isHidden(s, t2)) continue;
      if (hiddenByAny(n, t2)) continue;
      addKey(r, i, t2, o);
    }
  }
}
function addKey(e, n, t, r) {
  const i = e.indexOf(t);
  if (i !== -1) {
    e.splice(i, 1);
    if (n !== null) n.splice(i, 1);
  }
  e.push(t);
  if (n !== null) n.push(r);
}
function mergeEnumerableKeys(e, n) {
  const t = mergeTable(e);
  if (t === void 0) return mergeKeysOf(e, true, n);
  const r = tableOwnKeys(e, t);
  if (n === void 0) return r;
  const i = [];
  for (let e2 = 0; e2 < r.length; e2++) if (!isHidden(n, r[e2])) i.push(r[e2]);
  return i;
}
var mergeTraps = {
  get(e, n, t) {
    if (typeof n === "symbol") {
      if (n === $PROXY) return t;
      if (n === $RECORD) return e;
      if (n === $TARGET || n === $THIN) return void 0;
    }
    const r = e.table;
    let i;
    if (typeof r !== "object") {
      if (r + 1 < READS_FOR_TABLE) {
        e.table = r + 1;
        const t2 = e.sources, i2 = e.kinds;
        for (let r2 = t2.length - 1; r2 >= 0; r2--) {
          if (i2[r2] !== SOURCE_PLAIN) return mergeGet(e, n);
          const f2 = t2[r2][n];
          if (f2 !== void 0 || n in t2[r2]) return f2;
        }
        return void 0;
      }
      i = mergeTable(e);
      if (i === void 0) return mergeGet(e, n);
    } else if (r === null) return mergeGet(e, n);
    else i = r;
    const f = i.get(n);
    return f === void 0 ? void 0 : f[n];
  },
  has(e, n) {
    if (n === $PROXY) return true;
    if (n === $TARGET || n === $RECORD) return false;
    const t = mergeReadTable(e);
    if (t !== void 0) return t.has(n);
    return mergeHas(e, n);
  },
  set: trueFn,
  deleteProperty: trueFn,
  getOwnPropertyDescriptor(e, n) {
    if (n === $PROXY || n === $TARGET || n === $RECORD) return void 0;
    const t = mergeReadTable(e);
    if (t !== void 0) return tableDescriptor(e, t, n);
    return mergeDescriptor(e, n);
  },
  ownKeys(e) {
    return mergeEnumerableKeys(e);
  }
};
function merge3(...e) {
  if (e.length === 1 && typeof e[0] !== "function") return e[0];
  const n = new Array(e.length);
  const t = new Array(e.length);
  let r = 0;
  let i = void 0;
  let f = 0;
  for (let u2 = 0; u2 < e.length; u2++) {
    const o2 = e[u2];
    if (!o2) continue;
    f++;
    i = o2;
    if (typeof o2 === "function") {
      n[r] = createMemo(o2);
      t[r++] = SOURCE_MEMO;
      continue;
    }
    if ($PROXY in o2) {
      const e2 = recordOf(o2);
      if (e2 instanceof MergeView) {
        for (let i2 = 0; i2 < e2.sources.length; i2++) {
          n[r] = e2.sources[i2];
          t[r++] = e2.kinds[i2];
        }
      } else if (e2 !== void 0) {
        n[r] = e2;
        t[r++] = SOURCE_OMIT;
      } else {
        n[r] = o2;
        t[r++] = SOURCE_PROXY;
      }
      continue;
    }
    n[r] = o2;
    t[r++] = SOURCE_PLAIN;
  }
  if (r !== n.length) {
    n.length = r;
    t.length = r;
  }
  if (SUPPORTS_PROXY) {
    if (f === 1 && typeof i !== "function") return i;
    return new Proxy(new MergeView(n, t), mergeTraps);
  }
  const u = /* @__PURE__ */ Object.create(null);
  let o = false;
  let c = n.length - 1;
  for (let e2 = c; e2 >= 0; e2--) {
    const t2 = n[e2];
    if (!t2) {
      e2 === c && c--;
      continue;
    }
    const r2 = Object.getOwnPropertyNames(t2);
    for (let n2 = r2.length - 1; n2 >= 0; n2--) {
      const i2 = r2[n2];
      if (i2 === "__proto__" || i2 === "constructor") continue;
      if (!u[i2]) {
        o = o || e2 !== c;
        const n3 = Object.getOwnPropertyDescriptor(t2, i2);
        u[i2] = n3.get ? {
          enumerable: true,
          configurable: true,
          get: n3.get.bind(t2)
        } : n3;
      }
    }
  }
  if (!o) return n[c];
  const s = {};
  const d = Object.keys(u);
  for (let e2 = d.length - 1; e2 >= 0; e2--) {
    const n2 = d[e2], t2 = u[n2];
    if (t2.get) Object.defineProperty(s, n2, t2);
    else s[n2] = t2.value;
  }
  return s;
}

// node_modules/solid-js/dist/solid.js
var IS_DEV = false;
function children(fn) {
  const c = createMemo(fn, {
    lazy: true
  });
  const memo3 = createMemo(() => flatten(c()), {
    lazy: true,
    sync: true
  });
  memo3.toArray = () => {
    const v = memo3();
    return Array.isArray(v) ? v : v != null ? [v] : [];
  };
  return memo3;
}
var sharedConfig = {
  hydrating: false,
  registry: void 0,
  done: false
};
var _createMemo;
var _createErrorBoundary;
var _createEffect;
var _createLoadingBoundary;
var _hydrateStoreLike;
var createMemo2 = (...args) => {
  return (_createMemo || createMemo)(...args);
};
var createSignal2 = createSignal;
var createErrorBoundary2 = (...args) => (_createErrorBoundary || createErrorBoundary)(...args);
var createStore2 = (...args) => {
  return typeof args[0] === "function" && sharedConfig.hydrating ? _hydrateStoreLike(createStore, args[0], args[1] ?? {}, args[2]) : createStore(...args);
};
var createRoot2 = createRoot;
var createRenderEffect2 = createRenderEffect;
var createEffect2 = (...args) => (_createEffect || createEffect)(...args);
var createLoadingBoundary2 = (fn, fallback2, options) => (_createLoadingBoundary || createLoadingBoundary)(fn, fallback2, options);
function createComponent(Comp, props, name, loc) {
  return untrack(() => Comp(props || {}));
}
var narrowedError = (name) => {
  throw `Stale read from <${name}>.`;
};
function For(props) {
  const options = "fallback" in props ? {
    keyed: props.keyed,
    fallback: () => props.fallback
  } : {
    keyed: props.keyed
  };
  const owner = getOwner();
  let mapped;
  const create = () => runWithOwner(owner, () => mapArray(() => props.each, props.children, options));
  if (sharedConfig.hydrating) mapped = create();
  const list2 = () => (mapped ?? (mapped = create()))();
  return list2;
}
function Repeat(props) {
  const options = "fallback" in props ? {
    fallback: () => props.fallback
  } : {};
  options.from = () => props.from;
  return repeat(
    () => props.count,
    (index, c = props.children) => typeof c === "function" ? c(index) : c,
    options
  );
}
function Show(props) {
  const keyed = props.keyed;
  const conditionValue = createMemo(() => props.when, void 0);
  const condition = keyed ? conditionValue : createMemo(conditionValue, {
    equals: (a, b) => !a === !b,
    sync: true
  });
  let shown;
  return createMemo(() => {
    const c = condition(), run = shown = {};
    if (c) {
      const child2 = props.children;
      const fn = typeof child2 === "function" && child2.length > 0;
      return fn ? keyed ? untrack(() => child2(c), IS_DEV) : untrack(() => child2(() => {
        verdict && shown === run || condition() || narrowedError("Show");
        return conditionValue();
      }), IS_DEV) : child2;
    }
    return props.fallback;
  }, {
    sync: true
  });
}
function Switch(props) {
  const chs = children(() => props.children);
  const switchFunc = createMemo(() => {
    const mps = chs.toArray();
    let func = () => void 0;
    for (let i = 0; i < mps.length; i++) {
      const index = i;
      const mp = mps[i];
      if (mp == null) continue;
      const prevFunc = func;
      const conditionValue = createMemo(() => prevFunc() ? void 0 : mp.when, void 0);
      const condition = mp.keyed ? conditionValue : createMemo(conditionValue, {
        equals: (a, b) => !a === !b,
        sync: true
      });
      func = () => {
        const prev = prevFunc();
        if (prev) return prev;
        const c = condition();
        return c ? [index, c, conditionValue, mp] : void 0;
      };
    }
    return func;
  }, {
    sync: true
  });
  let shown;
  return createMemo(() => {
    const sel = shown = switchFunc()();
    if (!sel) return props.fallback;
    const [index, value, conditionValue, mp] = sel;
    const child2 = mp.children;
    const fn = typeof child2 === "function" && child2.length > 0;
    return fn ? mp.keyed ? untrack(() => child2(value), IS_DEV) : untrack(() => child2(() => {
      verdict && shown === sel || untrack(switchFunc)()?.[0] === index || narrowedError("Match");
      return conditionValue();
    }), IS_DEV) : child2;
  }, {
    sync: true
  });
}
function Match(props) {
  return props;
}
function Errored(props) {
  return createErrorBoundary2(() => props.children, (err, reset2) => {
    const f = props.fallback;
    return typeof f === "function" ? f(err, reset2) : f;
  });
}
function Loading(props) {
  const onOpt = "on" in props ? {
    on: () => props.on
  } : void 0;
  return createLoadingBoundary2(() => props.children, () => props.fallback, onOpt);
}
function Reveal(props) {
  return createRevealOrder(() => props.children, {
    order: () => props.order ?? "sequential",
    collapsed: () => !!props.collapsed
  });
}

// node_modules/@solidjs/universal/dist/universal.js
var transparentOptions = {
  transparent: true,
  sync: true
};
var syncOptions = {
  sync: true
};
var effect2 = (fn, effectFn, options) => createRenderEffect2(fn, effectFn, options ? {
  sync: true,
  ...options,
  transparent: !options.scope
} : transparentOptions);
var memo = (fn) => getOwner() ? createMemo2(() => fn(), syncOptions) : fn;
var named = (options, fallback2) => options;
var INNER_OWNED = {};
function createRenderer({
  createElement: createElement2,
  createTextNode: createTextNode2,
  createSentinel = () => createTextNode2(""),
  isTextNode,
  replaceText,
  insertNode: insertNode2,
  removeNode,
  cleanupNodes,
  setProperty,
  getParentNode,
  getFirstChild,
  getNextSibling
}) {
  function insert2(parent, accessor2, marker, initial, options) {
    const onUpdate = options && options.onUpdate;
    let effectOptions = options;
    if (onUpdate) {
      const {
        onUpdate: onUpdate2,
        ...rest
      } = options;
      effectOptions = rest;
    }
    effectOptions = named(effectOptions);
    const multi = marker !== void 0;
    if (multi && !initial) initial = [];
    if (typeof accessor2 !== "function") {
      accessor2 = normalize(accessor2, multi, true);
      if (typeof accessor2 !== "function") {
        insertExpression(parent, accessor2, initial, marker);
        onUpdate && onUpdate(accessor2);
        return;
      }
    }
    if (multi && initial.length === 0) {
      const sentinel = createSentinel();
      insertNode2(parent, sentinel, marker);
      initial = [sentinel];
    }
    let current = initial;
    let ran = false;
    effect2(() => {
      const value = normalize(accessor2(), multi, true);
      const again = ran;
      ran = true;
      if (typeof value !== "function") return value;
      effect2(() => normalize(value, multi), (inner2) => {
        insertExpression(parent, inner2, current, marker);
        current = inner2;
        onUpdate && onUpdate(current);
      }, again && !(options && options.schedule) ? {
        ...effectOptions,
        schedule: true
      } : effectOptions);
      return INNER_OWNED;
    }, (value) => {
      if (value === INNER_OWNED) return;
      insertExpression(parent, value, current, marker);
      current = value;
      onUpdate && onUpdate(current);
    }, effectOptions);
  }
  function insertExpression(parent, value, current, marker) {
    if (value === current) return;
    const t = typeof value, multi = marker !== void 0;
    if (t === "string" || t === "number") {
      if (t === "number") value = value.toString();
      const tc = typeof current;
      if (tc === "string" || tc === "number") {
        replaceText(getFirstChild(parent), value);
      } else {
        cleanChildren(parent, current, marker, createTextNode2(value));
      }
    } else if (value == null) {
      cleanChildren(parent, current, marker);
    } else if (Array.isArray(value)) {
      if (value.length === 0) {
        cleanChildren(parent, current, marker);
      } else {
        if (Array.isArray(current)) {
          if (current.length === 0) {
            appendNodes(parent, value, marker);
          } else reconcileArrays(parent, current, value);
        } else if (current == null) {
          appendNodes(parent, value);
        } else {
          reconcileArrays(parent, multi && current || [getFirstChild(parent)], value);
        }
      }
    } else {
      if (Array.isArray(current)) {
        cleanChildren(parent, current, multi ? marker : null, value);
      } else if (current == null || !getFirstChild(parent)) {
        insertNode2(parent, value);
      } else replaceNode(parent, value, getFirstChild(parent));
    }
  }
  function normalize(value, multi, doNotUnwrap) {
    value = flatten(value, {
      skipNonRendered: true,
      doNotUnwrap
    });
    if (doNotUnwrap && typeof value === "function") return value;
    if (multi && !Array.isArray(value)) value = [value != null ? value : ""];
    else if (multi && !value.length) value = [createSentinel()];
    if (Array.isArray(value)) {
      for (let i = 0, len = value.length; i < len; i++) {
        const item = value[i], t = typeof item;
        if (t === "string" || t === "number") value[i] = createTextNode2("" + item);
      }
    }
    return value;
  }
  function reconcileArrays(parentNode, a, b) {
    let bLength = b.length, aEnd = a.length, bEnd = bLength, aStart = 0, bStart = 0, after = getNextSibling(a[aEnd - 1]), map = null;
    const isLive = (n) => n && getParentNode(n) === parentNode;
    while (aStart < aEnd || bStart < bEnd) {
      if (a[aStart] === b[bStart] && isLive(a[aStart])) {
        aStart++;
        bStart++;
        continue;
      }
      while (a[aEnd - 1] === b[bEnd - 1] && isLive(a[aEnd - 1])) {
        aEnd--;
        bEnd--;
      }
      if (aEnd === aStart) {
        const node = bEnd < bLength ? bStart ? getNextSibling(b[bStart - 1]) : b[bEnd - bStart] : after;
        while (bStart < bEnd) insertNode2(parentNode, b[bStart++], node);
      } else if (bEnd === bStart) {
        while (aStart < aEnd) {
          if (!map || !map.has(a[aStart])) removeNode(parentNode, a[aStart]);
          aStart++;
        }
      } else if (a[aStart] === b[bEnd - 1] && b[bStart] === a[aEnd - 1]) {
        const anchor = a[aStart];
        do {
          insertNode2(parentNode, a[--aEnd], anchor);
          bStart++;
          if (aStart >= aEnd - 1 || bStart >= bEnd) break;
        } while (a[aStart] === b[bEnd - 1] && b[bStart] === a[aEnd - 1]);
      } else {
        if (!map) {
          map = /* @__PURE__ */ new Map();
          let i = bStart;
          while (i < bEnd) map.set(b[i], i++);
        }
        const index = map.get(a[aStart]);
        if (index != null) {
          if (bStart < index && index < bEnd) {
            let i = aStart, sequence = 1, t;
            while (++i < aEnd && i < bEnd) {
              if ((t = map.get(a[i])) == null || t !== index + sequence) break;
              sequence++;
            }
            if (sequence > index - bStart) {
              const node = a[aStart];
              while (bStart < index) insertNode2(parentNode, b[bStart++], node);
            } else replaceNode(parentNode, b[bStart++], a[aStart++]);
          } else aStart++;
        } else removeNode(parentNode, a[aStart++]);
      }
    }
  }
  function cleanChildren(parent, current, marker, replacement) {
    if (marker === void 0) {
      let removed;
      while (removed = getFirstChild(parent)) removeNode(parent, removed);
      replacement && insertNode2(parent, replacement);
      return "";
    }
    if (current.length) {
      let inserted = false;
      for (let i = current.length - 1; i >= 0; i--) {
        const el2 = current[i];
        if (replacement !== el2) {
          const isParent = getParentNode(el2) === parent;
          if (replacement && !inserted && !i) isParent ? replaceNode(parent, replacement, el2) : insertNode2(parent, replacement, marker);
          else isParent && removeNode(parent, el2);
        } else inserted = true;
      }
    } else if (replacement) insertNode2(parent, replacement, marker);
  }
  function appendNodes(parent, array, marker) {
    for (let i = 0, len = array.length; i < len; i++) insertNode2(parent, array[i], marker);
  }
  function replaceNode(parent, newNode, oldNode) {
    insertNode2(parent, newNode, oldNode);
    removeNode(parent, oldNode);
  }
  function collectNodes(value, nodes) {
    if (Array.isArray(value)) {
      for (let i = 0, len = value.length; i < len; i++) collectNodes(value[i], nodes);
    } else if (value != null && typeof value !== "string" && typeof value !== "number") {
      nodes.push(value);
    }
    return nodes;
  }
  function collectMounted(parent, value) {
    const nodes = collectNodes(value, []);
    if (!nodes.length && (typeof value === "string" || typeof value === "number")) {
      const node = getFirstChild(parent);
      if (node) nodes.push(node);
    }
    return nodes;
  }
  function defaultCleanupNodes(parent, nodes) {
    for (let i = 0, len = nodes.length; i < len; i++) {
      const node = nodes[i];
      if (getParentNode(node) === parent) removeNode(parent, node);
    }
  }
  function spread2(node, props, skipChildren, options) {
    const prevProps = {};
    const apply = (newProps) => {
      for (const prop in prevProps) {
        if (prop in newProps) continue;
        if (prop !== "ref") setProperty(node, prop, void 0, prevProps[prop]);
        delete prevProps[prop];
      }
      for (const prop in newProps) {
        const value = newProps[prop];
        if (value === prevProps[prop]) continue;
        if (prop === "ref") {
          (typeof value === "function" || Array.isArray(value)) && ref(() => value, node);
        } else setProperty(node, prop, value, prevProps[prop]);
        prevProps[prop] = value;
      }
    };
    const childrenOptions = () => named(options);
    if (Array.isArray(props)) {
      if (!skipChildren) insert2(node, () => {
        for (let i = props.length - 1; i >= 0; i--) {
          const s = resolveSource(props[i]);
          if (s != null && entryHas(s, "children")) return entryGet(s, "children");
        }
      }, void 0, void 0, childrenOptions());
      effect2(() => collectSources({}, props, void 0), apply, named(options));
      return prevProps;
    }
    if (!skipChildren) {
      if (typeof props !== "function" && props != null && hasStaticKeys(props)) {
        const desc = Object.getOwnPropertyDescriptor(props, "children");
        if (desc !== void 0) {
          if (desc.get === void 0) insert2(node, desc.value, void 0, void 0, childrenOptions());
          else insert2(node, () => props.children, void 0, void 0, childrenOptions());
        }
      } else insert2(node, () => {
        const s = resolveSource(props);
        return s != null ? entryGet(s, "children") : void 0;
      }, void 0, void 0, childrenOptions());
    }
    effect2(() => {
      const s = resolveSource(props);
      const newProps = {};
      const table = resolvedTable(s);
      if (table !== void 0) {
        for (const [prop, leaf] of table) {
          if (typeof prop !== "string" || prop === "children") continue;
          newProps[prop] = leaf[prop];
        }
        return newProps;
      }
      if (s != null) {
        const view = viewOf(s);
        if (view instanceof OmitView) collectProps(newProps, view, SOURCE_OMIT);
        else if (view !== void 0) collectSources(newProps, view.sources, view.kinds);
        else collectProps(newProps, s, $PROXY in s ? SOURCE_PROXY : SOURCE_PLAIN);
      }
      return newProps;
    }, apply, named(options));
    return prevProps;
  }
  function resolveSource(s) {
    return typeof s === "function" ? s() : s;
  }
  function entryHas(s, key) {
    const view = viewOf(s);
    return view instanceof OmitView ? sourceHas(view, SOURCE_OMIT, key) : key in s;
  }
  function entryGet(s, key) {
    const view = viewOf(s);
    return view instanceof OmitView ? sourceGet(view, SOURCE_OMIT, key) : s[key];
  }
  function collectSources(out, sources, kinds) {
    const resolved = [];
    const resolvedKinds = [];
    for (let i = 0; i < sources.length; i++) pushEntry(resolved, resolvedKinds, sources[i], kinds !== void 0 ? kinds[i] : SOURCE_MEMO);
    for (let i = 0; i < resolved.length; i++) collectProps(out, resolved[i], resolvedKinds[i], resolved, resolvedKinds, i + 1);
    return out;
  }
  function pushEntry(resolved, kinds, s, kind) {
    if (kind !== SOURCE_MEMO) {
      resolved.push(s);
      kinds.push(kind);
      return;
    }
    s = resolveSource(s);
    if (s == null) return;
    const view = viewOf(s);
    if (view instanceof OmitView) {
      resolved.push(view);
      kinds.push(SOURCE_OMIT);
    } else if (view !== void 0) {
      const f = view.sources, k = view.kinds;
      for (let j = 0; j < f.length; j++) pushEntry(resolved, kinds, f[j], k[j]);
    } else {
      resolved.push(s);
      kinds.push($PROXY in s ? SOURCE_PROXY : SOURCE_PLAIN);
    }
  }
  function collectProps(out, s, kind, later, laterKinds, from2) {
    const keys = sourceKeys(s, kind);
    outer: for (let i = 0; i < keys.length; i++) {
      const prop = keys[i];
      if (typeof prop !== "string" || prop === "children") continue;
      if (later !== void 0) {
        for (let j = from2; j < later.length; j++) if (sourceHas(later[j], laterKinds[j], prop)) continue outer;
      }
      out[prop] = sourceGet(s, kind, prop);
    }
    return out;
  }
  function applyRef(r, element) {
    Array.isArray(r) ? r.flat(Infinity).forEach((f) => f && f(element)) : r(element);
  }
  function ref(fn, element) {
    const resolved = untrack(fn);
    runRefCallback(() => applyRef(resolved, element));
  }
  return {
    render(code, element) {
      let disposer, disposed = false, mounted = [];
      const cleanup2 = cleanupNodes || defaultCleanupNodes;
      try {
        createRoot2((dispose2) => {
          disposer = dispose2;
          const tree = code();
          const renderOptions = {
            schedule: true,
            onUpdate(value) {
              mounted = collectMounted(element, value);
            }
          };
          if (false) ;
          insert2(element, () => tree, void 0, void 0, renderOptions);
        });
        flush();
      } catch (err) {
        if (disposer) disposer();
        cleanup2(element, mounted);
        throw err;
      }
      return () => {
        if (disposed) return;
        disposed = true;
        disposer();
        cleanup2(element, mounted);
        mounted = [];
      };
    },
    insert: insert2,
    spread: spread2,
    createElement: createElement2,
    createTextNode: createTextNode2,
    insertNode: insertNode2,
    setProp(node, name, value, prev) {
      setProperty(node, name, value, prev);
      return value;
    },
    mergeProps: merge3,
    effect: effect2,
    memo,
    createComponent,
    applyRef,
    ref
  };
}

// collections.ts
var HeightIndex = class {
  keys;
  heights;
  measured = /* @__PURE__ */ new Map();
  tree;
  positions;
  constructor(keys, estimate, previous) {
    this.keys = [...keys];
    this.positions = makeIndex(keys);
    this.heights = keys.map((key, index) => {
      const prior = previous?.measured.get(key);
      const height = prior ?? estimate(key, index);
      if (prior !== void 0) this.measured.set(key, prior);
      return finitePositive(height, "row height");
    });
    this.tree = Array(this.heights.length + 1).fill(0);
    for (let i = 0; i < this.heights.length; i++) this.add(i, this.heights[i]);
  }
  indexOf(key) {
    return this.positions.get(key);
  }
  heightAt(index) {
    return this.heights[index] ?? 0;
  }
  offset(index) {
    let i = Math.max(0, Math.min(this.heights.length, Math.floor(index)));
    let total = 0;
    while (i > 0) {
      total += this.tree[i];
      i -= i & -i;
    }
    return total;
  }
  get total() {
    return this.offset(this.heights.length);
  }
  /** Return the item containing a pixel offset in O(log n). */
  indexAt(offset) {
    const count = this.heights.length;
    if (count === 0) return 0;
    const target = Math.max(0, Math.min(this.total - Number.EPSILON, offset));
    let index = 0;
    let sum = 0;
    let bit = 1;
    while (bit << 1 <= count) bit <<= 1;
    for (; bit !== 0; bit >>= 1) {
      const next = index + bit;
      if (next <= count && sum + this.tree[next] <= target) {
        index = next;
        sum += this.tree[next];
      }
    }
    return Math.min(count - 1, index);
  }
  updateMeasured(key, height) {
    const index = this.positions.get(key);
    if (index === void 0 || !Number.isFinite(height) || height <= 0) return 0;
    const next = Math.max(1, height);
    const delta = next - this.heights[index];
    this.heights[index] = next;
    this.measured.set(key, next);
    if (delta !== 0) this.add(index, delta);
    return delta;
  }
  add(index, delta) {
    for (let i = index + 1; i < this.tree.length; i += i & -i) this.tree[i] += delta;
  }
};
var finitePositive = (n, name) => {
  if (!Number.isFinite(n) || n <= 0) throw new RangeError(`${name} must be a positive finite number`);
  return n;
};
var normalizedOverscan = (n) => Math.max(0, Math.floor(Number.isFinite(n) ? n : 2));
var mergeStyle = (style, required) => {
  if (typeof style === "string") {
    const suffix = Object.entries(required).map(([key, value]) => `${key.replace(/[A-Z]/g, (m) => `-${m.toLowerCase()}`)}:${value}`).join(";");
    return `${style}${style.trim().endsWith(";") || style.trim() === "" ? "" : ";"}${suffix}`;
  }
  return { ...style || {}, ...required };
};
var readItems = (source) => typeof source === "function" ? source() : source;
var itemKeys = (items, key) => {
  const keys = items.map((item, index) => key ? key(item, index) : index);
  if (new Set(keys).size !== keys.length) {
    throw new RangeError("Virtual collection keys must be unique");
  }
  return keys;
};
var makeIndex = (keys) => {
  const out = /* @__PURE__ */ new Map();
  keys.forEach((key, index) => {
    if (!out.has(key)) out.set(key, index);
  });
  return out;
};
var renderedKeys = (keys, indexByKey, pinned, start, end) => {
  const indices = /* @__PURE__ */ new Set();
  for (let i = start; i < end; i++) indices.add(i);
  for (const key of pinned) {
    const index = indexByKey.get(key);
    if (index !== void 0) indices.add(index);
  }
  return [...indices].sort((a, b) => a - b).map((index) => keys[index]);
};
var alignOffset = (current, viewport, start, extent, align) => {
  if (align === "start") return start;
  if (align === "center") return start + extent / 2 - viewport / 2;
  if (align === "end") return start + extent - viewport;
  if (start < current) return start;
  if (start + extent > current + viewport) return start + extent - viewport;
  return current;
};
var itemAttributes = (input, onInteraction) => {
  if (!input) return {};
  const output = {};
  for (const [key, value] of Object.entries(input)) {
    if (key === "id" || key === "role" || key === "title" || key === "tabIndex" || key.startsWith("aria-") || key.startsWith("data-")) {
      output[key] = value;
    } else if (/^on[A-Z]/.test(key) && typeof value === "function") {
      const interactionEvent = ["onPointerDown", "onPointerMove", "onPointerUp", "onPointerCancel", "onFocus", "onBlur"].includes(key);
      output[key] = (...args) => {
        if (interactionEvent) onInteraction();
        value(...args);
      };
    }
  }
  return output;
};
function VirtualList(props) {
  const fixedHeight = typeof props.itemHeight === "number" ? finitePositive(props.itemHeight, "itemHeight") : void 0;
  const defaultEstimate = finitePositive(props.estimatedItemHeight ?? fixedHeight ?? 40, "estimatedItemHeight");
  const overscan = normalizedOverscan(props.overscan);
  const [scrollTop, setScrollTop] = createSignal2(0);
  const [viewportHeight, setViewportHeight] = createSignal2(0);
  const [heightRevision, setHeightRevision] = createSignal2(0);
  const [pinned, setPinned] = createSignal2(/* @__PURE__ */ new Set());
  const rowHandles = /* @__PURE__ */ new Map();
  let viewport;
  let heightIndex = new HeightIndex([], () => defaultEstimate);
  let initialized = false;
  const items = createMemo2(() => readItems(props.items));
  const keys = createMemo2(() => itemKeys(items(), props.key));
  const indexByKey = createMemo2(() => makeIndex(keys()));
  const estimate = (index) => {
    const source = props.itemHeight;
    const value = typeof source === "function" ? source(items()[index], index) : source ?? defaultEstimate;
    return finitePositive(value, "itemHeight");
  };
  createEffect2(() => {
    const nextKeys = keys();
    const previous = heightIndex;
    const oldTop = untrack(() => viewport?.scrollTop ?? scrollTop());
    const anchorIndex = previous.keys.length ? previous.indexAt(oldTop) : 0;
    const anchorOffset = previous.keys.length ? oldTop - previous.offset(anchorIndex) : 0;
    const oldAnchorKey = previous.keys[anchorIndex];
    heightIndex = new HeightIndex(nextKeys, (_key, index) => estimate(index), previous);
    if (initialized && oldAnchorKey !== void 0) {
      let anchorKey = oldAnchorKey;
      let nextAnchorIndex = heightIndex.indexOf(anchorKey);
      if (nextAnchorIndex === void 0) {
        for (let i = anchorIndex + 1; i < previous.keys.length && nextAnchorIndex === void 0; i++) {
          anchorKey = previous.keys[i];
          nextAnchorIndex = heightIndex.indexOf(anchorKey);
        }
        for (let i = anchorIndex - 1; i >= 0 && nextAnchorIndex === void 0; i--) {
          anchorKey = previous.keys[i];
          nextAnchorIndex = heightIndex.indexOf(anchorKey);
        }
      }
      if (anchorKey !== void 0 && nextAnchorIndex !== void 0) {
        const offset = Math.min(anchorOffset, Math.max(0, heightIndex.heightAt(nextAnchorIndex) - 0.5));
        const adjusted = Math.max(0, heightIndex.offset(nextAnchorIndex) + offset);
        if (Math.abs(adjusted - oldTop) > 0.5) {
          viewport?.scrollTo(viewport.scrollLeft || 0, adjusted);
          setScrollTop(adjusted);
        }
      }
    }
    initialized = true;
    setHeightRevision((value) => value + 1);
    return void 0;
  }, () => {
  });
  createEffect2(() => {
    const validKeys = indexByKey();
    const current = pinned();
    const next = new Set([...current].filter((key) => validKeys.has(key)));
    if (next.size !== current.size || [...next].some((key) => !current.has(key))) setPinned(next);
    return void 0;
  }, () => {
  });
  const range = createMemo2(() => {
    heightRevision();
    const count = items().length;
    const height = viewportHeight();
    const firstVisible = heightIndex.indexAt(scrollTop());
    const start = Math.max(0, firstVisible - overscan);
    const lastVisible = heightIndex.indexAt(scrollTop() + (height > 0 ? height : defaultEstimate));
    const end = Math.min(count, Math.max(start, lastVisible + 1 + overscan));
    return { start, end };
  });
  const visibleKeys = createMemo2(() => renderedKeys(keys(), indexByKey(), pinned(), range().start, range().end));
  const refreshPinned = () => {
    const next = /* @__PURE__ */ new Set();
    for (const [key, node] of rowHandles) if (node.hasInteraction()) next.add(key);
    const current = pinned();
    if (next.size !== current.size || [...next].some((key) => !current.has(key))) setPinned(next);
  };
  const onInteraction = () => refreshPinned();
  const measureRow = (key, node) => {
    if (fixedHeight !== void 0) return;
    const height = node.getBoundingClientRect().height;
    if (height <= 0 || !Number.isFinite(height)) return;
    const oldTop = untrack(() => viewport?.scrollTop ?? scrollTop());
    const anchorIndex = heightIndex.keys.length ? heightIndex.indexAt(oldTop) : 0;
    const rowIndex = heightIndex.indexOf(key);
    const delta = heightIndex.updateMeasured(key, height);
    if (Math.abs(delta) < 0.25) return;
    setHeightRevision((value) => value + 1);
    if (rowIndex !== void 0 && rowIndex < anchorIndex) {
      const adjusted = Math.max(0, oldTop + delta);
      viewport?.scrollTo(viewport.scrollLeft || 0, adjusted);
      setScrollTop(adjusted);
    }
  };
  const setViewport = (node) => {
    viewport = node;
    setViewportHeight(viewport.clientHeight || 0);
    setScrollTop(viewport.scrollTop || 0);
    const unobserve = viewport.observeLayout(() => {
      if (!viewport) return;
      setViewportHeight(viewport.clientHeight || 0);
      onScroll();
    });
    onCleanup(unobserve);
  };
  const onScroll = () => {
    if (!viewport) return;
    setScrollTop(viewport.scrollTop || 0);
    refreshPinned();
    props.onScroll?.({ scrollLeft: viewport.scrollLeft || 0, scrollTop: viewport.scrollTop || 0 });
  };
  const getIndex = (key) => indexByKey().get(key) ?? -1;
  const keyAt2 = (index) => keys()[index];
  const itemNodeAt = (index) => {
    const key = keyAt2(index);
    return key === void 0 ? void 0 : rowHandles.get(key);
  };
  const scrollToKey = (key, align = "nearest") => {
    const index = indexByKey().get(key);
    if (index !== void 0) scrollToIndex(index, align);
  };
  const scrollToIndex = (index, align = "nearest") => {
    if (!Number.isFinite(index)) return;
    if (items().length === 0) return;
    const bounded = Math.max(0, Math.min(items().length - 1, Math.floor(index)));
    if (bounded < 0 || !viewport) return;
    const next = Math.max(0, alignOffset(viewport.scrollTop || 0, viewport.clientHeight || 0, heightIndex.offset(bounded), heightIndex.heightAt(bounded), align));
    viewport.scrollTo(viewport.scrollLeft || 0, next);
    setScrollTop(next);
  };
  const focusIndex = (index, align = "nearest") => {
    scrollToIndex(index, align);
    flush();
    itemNodeAt(index)?.focus();
  };
  const handle = {
    scrollToIndex,
    focusIndex,
    scrollToKey,
    focusKey(key, align = "nearest") {
      const index = indexByKey().get(key);
      if (index !== void 0) focusIndex(index, align);
    },
    indexForNode(id) {
      for (const [key, node] of rowHandles) if (node.contains(id)) return indexByKey().get(key);
    },
    getItemNode: itemNodeAt,
    getRenderedRange: () => range()
  };
  props.onVirtualHandle?.(handle);
  const onNavigate = (event) => {
    const current = handle.indexForNode(event.target);
    if (current === void 0) {
      if (event.target === viewport?.__solId && items().length && (event.action === "down" || event.action === "next" || event.action === "submit")) {
        focusIndex(range().start);
        event.consume();
      }
      return;
    }
    const delta = event.action === "down" || event.action === "next" ? 1 : event.action === "up" || event.action === "previous" ? -1 : 0;
    if (delta === 0) return;
    const next = current + delta;
    if (next < 0 || next >= items().length) return;
    focusIndex(next);
    event.consume();
  };
  const content = createElement("div", {
    style: () => {
      heightRevision();
      return { position: "relative", height: `${heightIndex.total}px`, minWidth: "100%" };
    }
  });
  insert(content, createComponent2(For, {
    get each() {
      return visibleKeys();
    },
    children: (key) => {
      const index = () => getIndex(key);
      const top = () => {
        heightRevision();
        return heightIndex.offset(Math.max(0, index()));
      };
      let unobserve = () => {
      };
      const row = createElement("div", {
        "data-solite-virtual-item": "true",
        tabIndex: -1,
        ref: (node) => {
          const measured = node;
          rowHandles.set(key, measured);
          unobserve();
          if (fixedHeight === void 0) unobserve = measured.observeLayout(() => measureRow(key, measured));
          measureRow(key, measured);
          onInteraction();
        },
        style: () => {
          return {
            position: "absolute",
            top: `${top()}px`,
            left: "0",
            right: "0",
            height: fixedHeight === void 0 ? void 0 : `${fixedHeight}px`,
            boxSizing: "border-box"
          };
        },
        onPointerDown: onInteraction,
        onPointerMove: onInteraction,
        onPointerUp: onInteraction,
        onPointerCancel: onInteraction,
        onFocus: onInteraction,
        onBlur: onInteraction
      }, () => {
        const i = index();
        return i >= 0 ? props.children(items()[i], i) : null;
      });
      spread(row, () => {
        const i = index();
        return i >= 0 ? itemAttributes(props.itemProps?.(items()[i], i), onInteraction) : {};
      }, true);
      onCleanup(() => {
        unobserve();
        rowHandles.delete(key);
        onInteraction();
      });
      return row;
    }
  }));
  return createElement("div", {
    id: props.id,
    class: props.class,
    role: props.role,
    tabIndex: props.tabIndex ?? 0,
    ref: setViewport,
    onScroll,
    onNavigate,
    onKeyDown: props.onKeyDown,
    onFocus: onInteraction,
    onBlur: onInteraction,
    style: () => mergeStyle(props.style, { position: "relative", overflow: "auto", display: "block" })
  }, content);
}
function VirtualGrid(props) {
  const cellWidth = finitePositive(props.cellWidth, "cellWidth");
  const cellHeight = finitePositive(props.cellHeight, "cellHeight");
  const gap = Math.max(0, Number.isFinite(props.gap) ? props.gap : 0);
  const overscan = normalizedOverscan(props.overscan);
  const [scrollTop, setScrollTop] = createSignal2(0);
  const [viewportHeight, setViewportHeight] = createSignal2(0);
  const [viewportWidth, setViewportWidth] = createSignal2(0);
  const [pinned, setPinned] = createSignal2(/* @__PURE__ */ new Set());
  const cellHandles = /* @__PURE__ */ new Map();
  let viewport;
  const items = createMemo2(() => readItems(props.items));
  const keys = createMemo2(() => itemKeys(items(), props.key));
  const indexByKey = createMemo2(() => makeIndex(keys()));
  createEffect2(() => {
    const validKeys = indexByKey();
    const current = pinned();
    const next = new Set([...current].filter((key) => validKeys.has(key)));
    if (next.size !== current.size || [...next].some((key) => !current.has(key))) setPinned(next);
    return void 0;
  }, () => {
  });
  const columns = createMemo2(() => Math.max(1, Math.floor(props.columns && props.columns > 0 ? props.columns : ((viewportWidth() || cellWidth) + gap) / (cellWidth + gap))));
  const rowHeight = cellHeight + gap;
  let previousColumns;
  createEffect2(() => {
    const nextColumns = columns();
    if (previousColumns !== void 0 && previousColumns !== nextColumns) {
      const oldTop = untrack(() => viewport?.scrollTop ?? scrollTop());
      const oldRow = Math.floor(oldTop / rowHeight);
      const anchorIndex = oldRow * previousColumns;
      const offset = oldTop - oldRow * rowHeight;
      const nextTop = Math.max(0, Math.floor(anchorIndex / nextColumns) * rowHeight + Math.min(offset, cellHeight));
      viewport?.scrollTo(viewport.scrollLeft || 0, nextTop);
      setScrollTop(nextTop);
    }
    previousColumns = nextColumns;
    return void 0;
  }, () => {
  });
  const totalRows = createMemo2(() => Math.ceil(items().length / columns()));
  const range = createMemo2(() => {
    const startRow = Math.min(totalRows(), Math.max(0, Math.floor(scrollTop() / rowHeight) - overscan));
    const visibleRows = viewportHeight() > 0 ? Math.ceil(viewportHeight() / rowHeight) : 1;
    const endRow = Math.min(totalRows(), Math.max(startRow, Math.ceil(scrollTop() / rowHeight) + visibleRows + overscan));
    return { start: startRow * columns(), end: Math.min(items().length, endRow * columns()) };
  });
  const visibleKeys = createMemo2(() => renderedKeys(keys(), indexByKey(), pinned(), range().start, range().end));
  const refreshPinned = () => {
    const next = /* @__PURE__ */ new Set();
    for (const [key, node] of cellHandles) if (node.hasInteraction()) next.add(key);
    const current = pinned();
    if (next.size !== current.size || [...next].some((key) => !current.has(key))) setPinned(next);
  };
  const onInteraction = () => refreshPinned();
  const setViewport = (node) => {
    viewport = node;
    setViewportHeight(viewport.clientHeight || 0);
    setViewportWidth(viewport.clientWidth || 0);
    setScrollTop(viewport.scrollTop || 0);
    const unobserve = viewport.observeLayout(() => {
      if (!viewport) return;
      setViewportHeight(viewport.clientHeight || 0);
      setViewportWidth(viewport.clientWidth || 0);
      onScroll();
    });
    onCleanup(unobserve);
  };
  const onScroll = () => {
    if (!viewport) return;
    setScrollTop(viewport.scrollTop || 0);
    setViewportWidth(viewport.clientWidth || 0);
    refreshPinned();
    props.onScroll?.({ scrollLeft: viewport.scrollLeft || 0, scrollTop: viewport.scrollTop || 0 });
  };
  const getIndex = (key) => indexByKey().get(key) ?? -1;
  const keyAt2 = (index) => keys()[index];
  const itemNodeAt = (index) => {
    const key = keyAt2(index);
    return key === void 0 ? void 0 : cellHandles.get(key);
  };
  const scrollToIndex = (index, align = "nearest") => {
    if (!Number.isFinite(index)) return;
    if (items().length === 0) return;
    const bounded = Math.max(0, Math.min(items().length - 1, Math.floor(index)));
    if (bounded < 0 || !viewport) return;
    const row = Math.floor(bounded / columns());
    const next = Math.max(0, alignOffset(viewport.scrollTop || 0, viewport.clientHeight || 0, row * rowHeight, cellHeight, align));
    viewport.scrollTo(viewport.scrollLeft || 0, next);
    setScrollTop(next);
  };
  const scrollToKey = (key, align = "nearest") => {
    const index = indexByKey().get(key);
    if (index !== void 0) scrollToIndex(index, align);
  };
  const focusIndex = (index, align = "nearest") => {
    scrollToIndex(index, align);
    flush();
    itemNodeAt(index)?.focus();
  };
  const handle = {
    scrollToIndex,
    focusIndex,
    scrollToKey,
    focusKey(key, align = "nearest") {
      const index = indexByKey().get(key);
      if (index !== void 0) focusIndex(index, align);
    },
    indexForNode(id) {
      for (const [key, node] of cellHandles) if (node.contains(id)) return indexByKey().get(key);
    },
    getItemNode: itemNodeAt,
    getRenderedRange: () => range()
  };
  props.onVirtualHandle?.(handle);
  const onNavigate = (event) => {
    const current = handle.indexForNode(event.target);
    if (current === void 0) {
      if (event.target === viewport?.__solId && items().length && (event.action === "down" || event.action === "next" || event.action === "submit")) {
        focusIndex(range().start);
        event.consume();
      }
      return;
    }
    const delta = event.action === "right" || event.action === "next" ? 1 : event.action === "left" || event.action === "previous" ? -1 : event.action === "down" ? columns() : event.action === "up" ? -columns() : 0;
    if (delta === 0) return;
    const next = current + delta;
    if (next < 0 || next >= items().length) return;
    focusIndex(next);
    event.consume();
  };
  const content = createElement("div", {
    style: () => ({
      position: "relative",
      width: `${columns() * cellWidth + Math.max(0, columns() - 1) * gap}px`,
      height: `${totalRows() * rowHeight - (totalRows() > 0 ? gap : 0)}px`
    })
  });
  insert(content, createComponent2(For, {
    get each() {
      return visibleKeys();
    },
    children: (key) => {
      const index = () => getIndex(key);
      const position = () => {
        const i = Math.max(0, index());
        return { left: i % columns() * (cellWidth + gap), top: Math.floor(i / columns()) * rowHeight };
      };
      const cell = createElement("div", {
        "data-solite-virtual-item": "true",
        tabIndex: -1,
        ref: (node) => {
          cellHandles.set(key, node);
          onInteraction();
        },
        style: () => {
          const p = position();
          return { position: "absolute", left: `${p.left}px`, top: `${p.top}px`, width: `${cellWidth}px`, height: `${cellHeight}px`, boxSizing: "border-box" };
        },
        onPointerDown: onInteraction,
        onPointerMove: onInteraction,
        onPointerUp: onInteraction,
        onPointerCancel: onInteraction,
        onFocus: onInteraction,
        onBlur: onInteraction
      }, () => {
        const i = index();
        return i >= 0 ? props.children(items()[i], i) : null;
      });
      spread(cell, () => {
        const i = index();
        return i >= 0 ? itemAttributes(props.itemProps?.(items()[i], i), onInteraction) : {};
      }, true);
      onCleanup(() => {
        cellHandles.delete(key);
        onInteraction();
      });
      return cell;
    }
  }));
  return createElement("div", {
    id: props.id,
    class: props.class,
    role: props.role,
    tabIndex: props.tabIndex ?? 0,
    ref: setViewport,
    onScroll,
    onNavigate,
    onKeyDown: props.onKeyDown,
    onFocus: onInteraction,
    onBlur: onInteraction,
    style: () => mergeStyle(props.style, { position: "relative", overflow: "auto", display: "block" })
  }, content);
}

// data.ts
var read2 = (value) => typeof value === "function" ? value() : value;
var el = (tag, props, ...children2) => createElement(tag, props, ...children2);
var stop = (event) => {
  event?.stopPropagation?.();
};
var keyToken = (key) => `${typeof key}:${String(key)}`;
var isInteractiveDescendant = (event) => {
  let node = Number(event?.target);
  const boundary = Number(event?.currentTarget?.__solId ?? event?.currentTarget);
  const getAttr = globalThis.__sol_getAttr;
  const getParent = globalThis.__sol_getParentNode;
  if (!Number.isFinite(node) || !getAttr || !getParent) return false;
  while (node && node !== boundary) {
    const role = (getAttr(node, "role") ?? "").toLowerCase();
    if (globalThis.__sol_isControl(node) || getAttr(node, "href") != null || getAttr(node, "contenteditable") === "true" || ["button", "checkbox", "combobox", "link", "option", "radio", "slider", "spinbutton", "switch", "textbox"].includes(role)) return true;
    node = getParent(node) ?? 0;
  }
  return false;
};
var setWith = (previous, value, enabled) => {
  const next = new Set(previous);
  if (enabled) next.add(value);
  else next.delete(value);
  return next;
};
function TreeView(props) {
  const getChildren = props.getChildren ?? ((item) => item?.children);
  const [internalExpanded, setInternalExpanded] = createSignal2(
    new Set(props.defaultExpandedKeys ?? [])
  );
  const [internalSelected, setInternalSelected] = createSignal2(
    new Set(props.defaultSelectedKeys ?? [])
  );
  const [lazyChildren, setLazyChildren] = createSignal2(/* @__PURE__ */ new Map());
  const [loadedKeys, setLoadedKeys] = createSignal2(/* @__PURE__ */ new Set());
  const [loadingKeys, setLoadingKeys] = createSignal2(/* @__PURE__ */ new Set());
  const [loadErrors, setLoadErrors] = createSignal2(/* @__PURE__ */ new Map());
  let virtual;
  let focusedKey;
  const expanded = () => props.expandedKeys ? new Set(read2(props.expandedKeys)) : internalExpanded();
  const selected = () => props.selectedKeys ? new Set(read2(props.selectedKeys)) : internalSelected();
  const childrenFor = (item, key) => lazyChildren().get(key) ?? getChildren(item) ?? [];
  const isBranch = (item, key) => childrenFor(item, key).length > 0 || (props.hasChildren ? props.hasChildren(item) : !!props.loadChildren && !loadedKeys().has(key));
  const rows = createMemo2(() => {
    const output = [];
    const seen = /* @__PURE__ */ new Set();
    const visit = (items, depth) => {
      for (let position = 0; position < items.length; position++) {
        const item = items[position];
        const key = props.getKey(item);
        if (seen.has(key)) continue;
        seen.add(key);
        const isExpanded = expanded().has(key);
        const children2 = childrenFor(item, key);
        output.push({ item, key, depth, expanded: isExpanded, branch: isBranch(item, key), busy: loadingKeys().has(key), position: position + 1, setSize: items.length });
        if (isExpanded && children2.length) visit(children2, depth + 1);
      }
    };
    visit(read2(props.items), 0);
    return output;
  });
  const publishExpanded = (key, value) => {
    const next = setWith(expanded(), key, value);
    if (!props.expandedKeys) setInternalExpanded(next);
    props.onExpandedChange?.([...next]);
  };
  const select = (row, additive) => {
    const old = selected();
    const next = props.multiple && additive ? setWith(old, row.key, !old.has(row.key)) : /* @__PURE__ */ new Set([row.key]);
    if (!props.selectedKeys) setInternalSelected(next);
    props.onSelectionChange?.([...next], row.item);
  };
  const expand = (row) => {
    if (!row.branch || row.expanded || loadingKeys().has(row.key)) return;
    if (!props.loadChildren || loadedKeys().has(row.key) || childrenFor(row.item, row.key).length) {
      publishExpanded(row.key, true);
      return;
    }
    setLoadingKeys(setWith(loadingKeys(), row.key, true));
    Promise.resolve().then(() => props.loadChildren(row.item)).then((children2) => {
      setLazyChildren(new Map(lazyChildren()).set(row.key, children2));
      setLoadedKeys(setWith(loadedKeys(), row.key, true));
      setLoadingKeys(setWith(loadingKeys(), row.key, false));
      setLoadErrors(new Map(loadErrors()).set(row.key, void 0));
      publishExpanded(row.key, true);
    }).catch((error) => {
      setLoadingKeys(setWith(loadingKeys(), row.key, false));
      setLoadErrors(new Map(loadErrors()).set(row.key, error));
      props.onLoadError?.(row.item, error);
    });
  };
  const toggle = (row) => {
    if (row.expanded) publishExpanded(row.key, false);
    else expand(row);
  };
  const focusIndex = (index) => {
    const bounded = Math.max(0, Math.min(rows().length - 1, index));
    if (rows()[bounded]) focusedKey = rows()[bounded].key;
    virtual?.focusIndex(bounded);
  };
  const renderRow = (row, index) => {
    const isSelected = () => selected().has(row.key);
    const label = props.renderItem ? () => props.renderItem(row.item, { key: row.key, depth: row.depth, expanded: row.expanded, selected: isSelected() }) : props.label ? props.label(row.item) : String(row.item ?? "");
    const disclosure = row.branch ? el("button", {
      type: "button",
      tabIndex: -1,
      "aria-label": row.expanded ? "Collapse" : "Expand",
      "aria-expanded": String(row.expanded),
      disabled: row.busy,
      onClick: (event) => {
        stop(event);
        focusedKey = row.key;
        virtual?.focusIndex(index);
        toggle(row);
      },
      style: { width: "20px", flex: "0 0 20px", padding: "0", border: "0", background: "transparent" }
    }, row.busy ? "\u2026" : row.expanded ? "\u25BE" : "\u25B8") : el("span", { "aria-hidden": "true", style: { width: "20px", flex: "0 0 20px" } });
    return el("div", {
      class: "solite-tree-row",
      "data-tree-key": keyToken(row.key),
      style: { display: "flex", alignItems: "center", width: "100%", paddingLeft: `${row.depth * 18}px`, boxSizing: "border-box" },
      onClick: (event) => {
        if (isInteractiveDescendant(event)) return;
        focusedKey = row.key;
        virtual?.focusIndex(index);
        select(row, true);
      },
      title: () => {
        const error = loadErrors().get(row.key);
        return error ? String(error) : void 0;
      }
    }, disclosure, el("span", { style: { minWidth: "0", overflow: "hidden", textOverflow: "ellipsis" } }, label));
  };
  const onKeyDown = (event) => {
    if (isInteractiveDescendant(event)) return;
    const list3 = rows();
    if (!list3.length) return;
    const current = Math.max(0, list3.findIndex((row2) => row2.key === focusedKey));
    const row = list3[current];
    switch (event.key) {
      case "ArrowDown":
        focusIndex(Math.min(list3.length - 1, current + 1));
        break;
      case "ArrowUp":
        focusIndex(Math.max(0, current - 1));
        break;
      case "Home":
        focusIndex(0);
        break;
      case "End":
        focusIndex(list3.length - 1);
        break;
      case "ArrowRight":
        if (row.branch && !row.expanded) expand(row);
        else if (row.expanded) focusIndex(Math.min(list3.length - 1, current + 1));
        else return;
        break;
      case "ArrowLeft":
        if (row.expanded) publishExpanded(row.key, false);
        else if (row.depth > 0) {
          const parent = [...list3.slice(0, current)].reverse().find((candidate) => candidate.depth === row.depth - 1);
          if (parent) focusIndex(list3.indexOf(parent));
          else return;
        } else return;
        break;
      case "Enter":
      case " ":
        select(row, !!(event.ctrlKey || event.metaKey));
        break;
      default:
        return;
    }
    event.preventDefault?.();
  };
  const onNavigate = (event) => {
    const list3 = rows();
    const index = virtual?.indexForNode(event.target) ?? -1;
    if (index < 0) return;
    const row = list3[index];
    focusedKey = row.key;
    if (event.action === "submit") {
      select(row, true);
      event.consume();
    } else if (event.action === "right") {
      if (row.branch && !row.expanded) {
        expand(row);
        event.consume();
      } else if (row.expanded && list3[index + 1]?.depth === row.depth + 1) {
        focusIndex(index + 1);
        event.consume();
      }
    } else if (event.action === "left") {
      if (row.expanded) {
        publishExpanded(row.key, false);
        event.consume();
      } else if (row.depth > 0) {
        const parent = [...list3.slice(0, index)].reverse().find((candidate) => candidate.depth === row.depth - 1);
        if (parent) {
          focusIndex(list3.indexOf(parent));
          event.consume();
        }
      }
    }
  };
  const list2 = createComponent2(VirtualList, {
    items: rows,
    itemHeight: props.rowHeight ?? 28,
    overscan: props.overscan ?? 3,
    key: (row) => row.key,
    children: renderRow,
    role: "group",
    tabIndex: -1,
    class: props.class,
    style: props.style,
    onVirtualHandle: (handle) => {
      virtual = handle;
    },
    itemProps: (row) => ({
      id: `solite-tree-${keyToken(row.key)}`,
      role: "treeitem",
      "aria-level": row.depth + 1,
      "aria-posinset": row.position,
      "aria-setsize": row.setSize,
      "aria-expanded": row.branch ? String(row.expanded) : void 0,
      "aria-selected": String(selected().has(row.key)),
      "aria-busy": row.busy ? "true" : void 0,
      tabIndex: -1,
      onFocus: () => {
        focusedKey = row.key;
      }
    })
  });
  return el("div", {
    id: props.id,
    class: props.class,
    role: "tree",
    tabIndex: 0,
    "aria-label": props["aria-label"] ?? "Tree",
    "aria-multiselectable": props.multiple ? "true" : void 0,
    onKeyDown,
    onNavigate,
    style: () => typeof props.style === "string" ? `${props.style}${/(^|;)\s*height\s*:/i.test(props.style) ? "" : ";height:100%"};min-height:0` : { height: "100%", ...props.style ?? {}, minHeight: "0" }
  }, list2);
}
function DataGrid(props) {
  const [internalSort, setInternalSort] = createSignal2(props.defaultSort ?? null);
  const [internalFilter, setInternalFilter] = createSignal2(props.defaultFilterText ?? "");
  const [internalSelected, setInternalSelected] = createSignal2(new Set(props.defaultSelectedKeys ?? []));
  const [widths, setWidths] = createSignal2({});
  const [headerOffset, setHeaderOffset] = createSignal2(0);
  let virtual;
  let resize;
  let selectionAnchor;
  let focusedIndex = 0;
  let activeZone = "row";
  const columns = () => read2(props.columns);
  const sourceRows = () => read2(props.rows);
  const query = () => props.filterText !== void 0 ? read2(props.filterText) : internalFilter();
  const selected = () => props.selectedKeys ? new Set(read2(props.selectedKeys)) : internalSelected();
  const sortState = () => props.sort !== void 0 ? read2(props.sort) : internalSort();
  const colWidth = (column) => widths()[column.key] ?? column.width ?? 140;
  const totalWidth = () => columns().reduce((sum, column) => sum + colWidth(column), 0);
  const valueFor = (row, column) => column.value ? column.value(row) : row?.[column.key];
  const processedEntries = createMemo2(() => {
    const q = query().trim().toLocaleLowerCase();
    let result = sourceRows().map((row, sourceIndex) => ({ row, sourceIndex }));
    if (q) result = result.filter(({ row }) => {
      if (props.filterRow) return props.filterRow(row, q);
      return columns().some((column) => column.filterable !== false && String(valueFor(row, column) ?? "").toLocaleLowerCase().includes(q));
    });
    const sorting = sortState();
    if (sorting) {
      const column = columns().find((candidate) => candidate.key === sorting.key);
      if (column) result.sort((a, b) => {
        const order = column.compare ? column.compare(a.row, b.row) : compareValues(valueFor(a.row, column), valueFor(b.row, column));
        return (sorting.direction === "asc" ? order : -order) || a.sourceIndex - b.sourceIndex;
      });
    }
    return result;
  });
  const processedRows = createMemo2(() => processedEntries().map((entry) => entry.row));
  const sourceIndexAt = (index) => processedEntries()[index]?.sourceIndex ?? index;
  const setSort = (key) => {
    const column = columns().find((candidate) => candidate.key === key);
    if (!column?.sortable) return;
    const current = sortState();
    const next = current?.key === key ? { key, direction: current.direction === "asc" ? "desc" : "asc" } : { key, direction: "asc" };
    if (props.sort === void 0) setInternalSort(next);
    props.onSortChange?.(next);
  };
  const selectRow = (row, index, event) => {
    focusedIndex = index;
    virtual?.focusIndex(index);
    const key = props.rowKey(row, sourceIndexAt(index));
    let next;
    if (props.multiple && event.shiftKey && selectionAnchor !== void 0) {
      next = new Set(selected());
      const start = Math.min(selectionAnchor, index);
      const end = Math.max(selectionAnchor, index);
      for (let i = start; i <= end; i++) if (processedRows()[i]) next.add(props.rowKey(processedRows()[i], sourceIndexAt(i)));
    } else if (props.multiple && (event.ctrlKey || event.metaKey || event.ctrlKey === void 0 && event.metaKey === void 0)) {
      next = setWith(selected(), key, !selected().has(key));
      selectionAnchor = index;
    } else {
      next = /* @__PURE__ */ new Set([key]);
      selectionAnchor = index;
    }
    if (!props.selectedKeys) setInternalSelected(next);
    props.onSelectionChange?.([...next], row);
  };
  const setColumnWidth = (column, width) => {
    const min = column.minWidth ?? 48;
    const max = column.maxWidth ?? 1200;
    const bounded = Math.max(min, Math.min(max, width));
    setWidths({ ...widths(), [column.key]: bounded });
    props.onColumnResize?.(column.key, bounded);
  };
  const startResize = (column, event) => {
    event.preventDefault?.();
    event.stopPropagation?.();
    resize = { key: column.key, x: event.clientX ?? event.x ?? 0, width: colWidth(column) };
    event.currentTarget?.setPointerCapture?.(event.pointerId);
  };
  const moveResize = (event) => {
    if (!resize) return;
    const column = columns().find((candidate) => candidate.key === resize?.key);
    if (column) setColumnWidth(column, resize.width + (event.clientX ?? event.x ?? resize.x) - resize.x);
  };
  const endResize = () => {
    resize = void 0;
  };
  let focusedColumn = 0;
  const onNavigate = (event) => {
    let index = focusedIndex;
    const current = virtual?.getItemNode(index);
    if (!current?.contains(event.target)) {
      index = virtual?.indexForNode(event.target) ?? -1;
    }
    if (index < 0 || !processedRows()[index]) return;
    focusedIndex = index;
    if (event.action === "submit") {
      selectRow(processedRows()[index], index, {});
      event.consume();
    } else if (event.action === "left" || event.action === "right") {
      const count = columns().length;
      if (count) {
        focusedColumn = Math.max(0, Math.min(count - 1, focusedColumn + (event.action === "right" ? 1 : -1)));
        virtual?.focusIndex(index);
        event.consume();
      }
    }
  };
  const headerCell = (column, columnIndex) => {
    const sorting = () => sortState()?.key === column.key ? sortState()?.direction : void 0;
    const resizeHandle = el("div", {
      role: "separator",
      "aria-orientation": "vertical",
      "aria-label": `Resize ${column.title} column`,
      tabIndex: 0,
      onPointerDown: (event) => startResize(column, event),
      onPointerMove: moveResize,
      onPointerUp: endResize,
      onPointerCancel: endResize,
      onClick: stop,
      onKeyDown: (event) => {
        if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
          setColumnWidth(column, colWidth(column) + (event.key === "ArrowRight" ? 8 : -8));
          event.preventDefault?.();
        }
      },
      style: { position: "absolute", right: "-3px", top: "0", width: "6px", height: "100%", cursor: "col-resize", touchAction: "none" }
    });
    return el("div", {
      role: "columnheader",
      "aria-colindex": columnIndex + 1,
      tabIndex: 0,
      "aria-sort": () => sorting() === "asc" ? "ascending" : sorting() === "desc" ? "descending" : "none",
      onClick: () => setSort(column.key),
      onFocus: () => {
        activeZone = "header";
      },
      onKeyDown: (event) => {
        if (event.key === "Enter" || event.key === " ") {
          setSort(column.key);
          event.preventDefault?.();
        }
      },
      style: () => ({ position: "relative", flex: `0 0 ${colWidth(column)}px`, width: `${colWidth(column)}px`, minWidth: `${colWidth(column)}px`, boxSizing: "border-box", overflow: "hidden", padding: "6px 10px", fontWeight: "600" })
    }, column.title, () => sorting() ? sorting() === "asc" ? " \u25B2" : " \u25BC" : "", resizeHandle);
  };
  const headerViewport = el("div", {
    role: "rowgroup",
    style: { overflow: "hidden", flex: `0 0 ${props.headerHeight ?? 34}px`, height: `${props.headerHeight ?? 34}px`, width: "100%" }
  }, el("div", {
    role: "row",
    "aria-rowindex": 1,
    style: () => ({ display: "flex", width: `${totalWidth()}px`, height: "100%", transform: `translateX(-${headerOffset()}px)` })
  }, () => columns().map((column, index) => headerCell(column, index))));
  const setFilter = (event) => {
    const text = String(event.value ?? "");
    if (props.filterText === void 0) setInternalFilter(text);
    props.onFilterTextChange?.(text);
  };
  const filterControl = props.filterable === false ? null : el("div", {
    role: "presentation",
    style: { flex: "0 0 auto", padding: "4px 0" }
  }, el("input", {
    type: "search",
    "aria-label": "Filter rows",
    placeholder: props.filterPlaceholder ?? "Filter\u2026",
    value: query,
    onInput: setFilter,
    onFocus: () => {
      activeZone = "filter";
    },
    style: { width: "100%", boxSizing: "border-box" }
  }));
  const body = createComponent2(VirtualList, {
    items: processedRows,
    itemHeight: props.rowHeight ?? 32,
    overscan: props.overscan ?? 4,
    key: (_row, index) => props.rowKey(_row, sourceIndexAt(index)),
    role: "rowgroup",
    tabIndex: -1,
    style: { width: "100%", height: `calc(100% - ${props.headerHeight ?? 34}px)`, minHeight: "0", flex: "1 1 auto" },
    onScroll: (event) => setHeaderOffset(event.scrollLeft || 0),
    itemProps: (row, index) => ({
      role: "row",
      "aria-rowindex": index + 2,
      "aria-selected": String(selected().has(props.rowKey(row, sourceIndexAt(index)))),
      tabIndex: -1,
      onFocus: () => {
        focusedIndex = index;
        activeZone = "row";
      }
    }),
    onVirtualHandle: (handle) => {
      virtual = handle;
    },
    children: (row, index) => el("div", {
      style: () => ({ ...props.renderRow ? {} : { display: "flex" }, width: `${totalWidth()}px`, height: "100%", boxSizing: "border-box" }),
      onClick: (event) => {
        if (!isInteractiveDescendant(event)) selectRow(row, index, event);
      }
    }, () => {
      const cells = columns().map((column, columnIndex) => {
        const value = valueFor(row, column);
        const content = column.render ? column.render(row, index) : String(value ?? "");
        return el("div", {
          role: "gridcell",
          "aria-colindex": columnIndex + 1,
          "aria-selected": focusedIndex === index && focusedColumn === columnIndex ? "true" : void 0,
          onClick: column.interactive ? stop : void 0,
          style: () => ({ flex: `0 0 ${colWidth(column)}px`, width: `${colWidth(column)}px`, minWidth: `${colWidth(column)}px`, boxSizing: "border-box", overflow: "hidden", padding: "6px 10px", whiteSpace: "nowrap", textOverflow: "ellipsis" })
        }, content);
      });
      return props.renderRow ? props.renderRow(row, { index, selected: selected().has(props.rowKey(row, sourceIndexAt(index))), cells }) : cells;
    })
  });
  const root = el("div", {
    id: props.id,
    class: props.class,
    role: "grid",
    tabIndex: 0,
    "aria-label": props["aria-label"] ?? "Data grid",
    "aria-rowcount": () => processedRows().length + 1,
    "aria-colcount": () => columns().length,
    "aria-multiselectable": props.multiple ? "true" : void 0,
    onNavigate,
    onKeyDown: (event) => {
      if (activeZone !== "row" || isInteractiveDescendant(event)) return;
      focusedIndex = virtual?.indexForNode(event.target) ?? focusedIndex;
      if (event.key === "ArrowDown" || event.key === "ArrowUp") {
        focusedIndex = Math.max(0, Math.min(processedRows().length - 1, focusedIndex + (event.key === "ArrowDown" ? 1 : -1)));
        virtual?.focusIndex(focusedIndex);
        event.preventDefault?.();
      } else if ((event.key === "Enter" || event.key === " ") && processedRows()[focusedIndex]) {
        selectRow(processedRows()[focusedIndex], focusedIndex, event);
        event.preventDefault?.();
      }
    },
    style: () => typeof props.style === "string" ? `${props.style};display:flex;flex-direction:column;min-height:0;overflow:hidden` : { ...props.style ?? {}, display: "flex", flexDirection: "column", minHeight: "0", overflow: "hidden" }
  }, filterControl, headerViewport, body);
  const sourceKeys2 = createMemo2(() => new Set(sourceRows().map((row, index) => props.rowKey(row, index))));
  createEffect2(() => {
    const valid = sourceKeys2();
    if (!props.selectedKeys) {
      const current = internalSelected();
      const next = new Set([...current].filter((key) => valid.has(key)));
      if (next.size !== current.size) setInternalSelected(next);
    }
  }, () => {
  });
  return root;
}
function compareValues(a, b) {
  if (a == null && b == null) return 0;
  if (a == null) return -1;
  if (b == null) return 1;
  if (typeof a === "number" && typeof b === "number") return a - b;
  if (typeof a === "boolean" && typeof b === "boolean") return Number(a) - Number(b);
  const left = String(a).toLocaleLowerCase();
  const right = String(b).toLocaleLowerCase();
  return left < right ? -1 : left > right ? 1 : 0;
}

// runtime.ts
var [keyboardFrame, setKeyboardFrame] = createSignal2({
  occlusion: null,
  visible: false,
  docked: false,
  phase: "idle",
  transition: 0,
  capabilities: { nativeAccessory: false, overlayAboveKeyboard: false, interactiveDismissal: false }
});
globalThis.__sol_publish_keyboard = (json) => setKeyboardFrame(JSON.parse(json));
function useKeyboard() {
  return keyboardFrame;
}
function keyboardStyle(mode, offset = 0) {
  const gap = Number.isFinite(offset) ? Math.max(0, offset) : 0;
  if (mode === "resize") return { "max-height": `max(0px, calc(var(--solite-usable-height) - ${gap}px))` };
  if (mode === "padding") return { "padding-bottom": `calc(var(--solite-bottom-occlusion) + ${gap}px)` };
  return { transform: `translateY(calc(var(--solite-safe-area-inset-bottom) - var(--solite-bottom-occlusion) - ${gap}px))` };
}
function bindKeyboardChat(scrollport, options = {}) {
  const contacts = /* @__PURE__ */ new Set();
  const end = () => options.inverted ? 0 : Math.max(0, scrollport.scrollHeight - scrollport.clientHeight);
  const atEnd = () => Math.abs(end() - scrollport.scrollTop) <= 2;
  let pinned = atEnd();
  const reconcile2 = () => {
    const lift = options.lift ?? "whenAtEnd";
    if (contacts.size || lift === "never" || lift === "whenAtEnd" && !pinned) return;
    const target = end();
    if (Math.abs(target - scrollport.scrollTop) > 0.5) scrollport.scrollTo(scrollport.scrollLeft, target);
  };
  const unobserve = scrollport.observeLayout(reconcile2);
  const pointerEnd = (event) => {
    contacts.delete(event.pointerId);
    if (!contacts.size) pinned = atEnd();
  };
  return {
    onScroll: () => {
      pinned = atEnd();
    },
    onPointerDown: (event) => {
      contacts.add(event.pointerId);
    },
    onPointerUp: pointerEnd,
    onPointerCancel: pointerEnd,
    dispose: unobserve
  };
}
var WeakHandle = globalThis.WeakRef;
var handleCache = /* @__PURE__ */ new Map();
var handleFinalizer = typeof globalThis.FinalizationRegistry === "function" ? new globalThis.FinalizationRegistry((id) => {
  const entry = handleCache.get(id);
  if (entry && typeof entry.deref === "function" && !entry.deref()) {
    handleCache.delete(id);
  }
}) : void 0;
var handleCacheFallbackLimit = 4096;
var layoutObservers = /* @__PURE__ */ new Map();
var interactionNodeIds = /* @__PURE__ */ new Set();
var interactionRevision = 0;
var readMeasurement = (id) => globalThis.__sol_measure?.(id) ?? [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
var measurementSnapshot = (id) => [...readMeasurement(id), interactionRevision];
var measurementChanged = (a, b) => a.length !== b.length || a.some((value, index) => Math.abs(value - b[index]) >= 0.01);
var subscribeLayout = (id, callback) => {
  let callbacks = layoutObservers.get(id);
  if (!callbacks) layoutObservers.set(id, callbacks = /* @__PURE__ */ new Map());
  callbacks.set(callback, measurementSnapshot(id));
  return () => {
    const current = layoutObservers.get(id);
    current?.delete(callback);
    if (current?.size === 0) layoutObservers.delete(id);
  };
};
var notifyLayoutObservers = () => {
  let notified = false;
  for (const [id, callbacks] of layoutObservers) {
    const next = measurementSnapshot(id);
    for (const [callback, previous] of [...callbacks]) {
      if (!measurementChanged(previous, next) || !callbacks.has(callback)) continue;
      callbacks.set(callback, next);
      notified = true;
      try {
        callback();
      } catch (error) {
        console.error("Solite layout observer failed:", error);
      }
    }
  }
  if (notified) flush();
  return notified;
};
var hasInteractionInSubtree = (id) => {
  for (const interactionId of interactionNodeIds) {
    let current = interactionId;
    while (current != null) {
      if (current === id) return true;
      current = __sol_getParentNode(current);
    }
  }
  return false;
};
var createNodeHandle = (id) => ({
  __solId: id,
  focus: () => __sol_requestFocus(id, true),
  blur: () => __sol_requestFocus(id, false),
  get clientWidth() {
    return readMeasurement(id)[4] || 0;
  },
  get clientHeight() {
    return readMeasurement(id)[5] || 0;
  },
  get scrollWidth() {
    return readMeasurement(id)[6] || 0;
  },
  get scrollHeight() {
    return readMeasurement(id)[7] || 0;
  },
  get scrollTop() {
    return readMeasurement(id)[8] || 0;
  },
  get scrollLeft() {
    return readMeasurement(id)[9] || 0;
  },
  getBoundingClientRect() {
    const [x, y, width, height] = readMeasurement(id);
    return { x, y, left: x, top: y, right: x + width, bottom: y + height, width, height };
  },
  scrollTo(x, y) {
    globalThis.__sol_scroll_to?.(id, x, y);
  },
  scrollIntoView() {
    globalThis.__sol_scroll_into_view?.(id);
  },
  observeLayout(callback) {
    return subscribeLayout(id, callback);
  },
  hasInteraction() {
    return hasInteractionInSubtree(id);
  },
  contains(nodeId) {
    let current = nodeId;
    while (current != null) {
      if (current === id) return true;
      current = __sol_getParentNode(current);
    }
    return false;
  }
});
var wrap2 = (id) => {
  const cached = handleCache.get(id);
  const existing = cached && typeof cached.deref === "function" ? cached.deref() : cached;
  if (existing) return existing;
  const created = createNodeHandle(id);
  handleCache.set(id, WeakHandle ? new WeakHandle(created) : created);
  if (WeakHandle) handleFinalizer?.register(created, id);
  else if (handleCache.size > handleCacheFallbackLimit) {
    const removeCount = handleCache.size - handleCacheFallbackLimit;
    let removed = 0;
    for (const key of handleCache.keys()) {
      if (removed++ >= removeCount) break;
      handleCache.delete(key);
    }
  }
  return created;
};
globalThis.__sol_nodeHandle = wrap2;
globalThis.__sol_notify_layout = notifyLayoutObservers;
globalThis.__sol_set_interaction_nodes = (ids) => {
  const next = new Set(ids);
  if (next.size === interactionNodeIds.size && [...next].every((id) => interactionNodeIds.has(id))) return;
  interactionNodeIds.clear();
  for (const id of next) interactionNodeIds.add(id);
  interactionRevision++;
  flush();
};
globalThis.__sol_forgetHandles = (ids) => {
  for (const id of ids) {
    handleCache.delete(id);
    layoutObservers.delete(id);
  }
};
var unwrap = (n) => typeof n === "number" ? n : n?.__solId ?? 0;
var unwrapOpt = (n) => n == null ? null : typeof n === "number" ? n : n.__solId;
var toPathParts = (path) => path === "" ? [] : path.split(".").map((part) => /^\d+$/.test(part) ? Number(part) : part);
var normalizeStateValue = (value) => value && typeof value === "object" ? value : {};
var stateStore = createStore2(normalizeStateValue({}));
var stateMap = stateStore[0];
var setStateForPath = stateStore[1];
var proxyCache = /* @__PURE__ */ new Map();
var getStateValue = (parts) => {
  let current = stateMap;
  for (const p of parts) {
    if (current == null || typeof current !== "object" && !Array.isArray(current)) {
      return void 0;
    }
    current = current[p];
  }
  return current;
};
var setStateForParts = (parts, value) => {
  if (parts.length === 0) {
    const [nextState, nextSetter] = createStore2(normalizeStateValue(value));
    stateMap = nextState;
    setStateForPath = nextSetter;
    proxyCache.clear();
    flush();
    return;
  }
  setStateForPath((draft) => {
    let target = draft;
    for (const part of parts.slice(0, -1)) target = target[part];
    target[parts[parts.length - 1]] = value;
  });
  flush();
};
var propToPart = (raw) => {
  if (typeof raw !== "string") {
    return void 0;
  }
  return /^\d+$/.test(raw) ? Number(raw) : raw;
};
var makeStateProxy = (path) => {
  const key = path.join(".");
  if (proxyCache.has(key)) {
    return proxyCache.get(key);
  }
  const proxy = new Proxy(
    {},
    {
      get: (_target, rawProp) => {
        if (typeof rawProp === "symbol") {
          return stateMap[rawProp];
        }
        const part = propToPart(rawProp);
        if (part === void 0) {
          return stateMap[rawProp];
        }
        const nextParts = [...path, part];
        const value = getStateValue(nextParts);
        if (value === null || value === void 0) {
          return value;
        }
        return typeof value === "object" ? makeStateProxy(nextParts) : value;
      },
      set: (_target, rawProp, value) => {
        if (typeof rawProp === "symbol") {
          return false;
        }
        const part = propToPart(rawProp);
        if (part === void 0) {
          return false;
        }
        const nextParts = [...path, part];
        setStateForParts([...nextParts], value);
        __sol_state_set(nextParts.join("."), JSON.stringify(value));
        return true;
      },
      ownKeys: () => {
        const value = getStateValue(path);
        return value && typeof value === "object" ? Reflect.ownKeys(value) : [];
      },
      getOwnPropertyDescriptor: (_target, rawProp) => {
        if (typeof rawProp === "symbol") {
          return {
            configurable: true,
            enumerable: true,
            value: stateMap[rawProp],
            writable: true
          };
        }
        const part = propToPart(rawProp);
        if (part === void 0) {
          return void 0;
        }
        const next = getStateValue([...path, part]);
        if (next === void 0) {
          return void 0;
        }
        return {
          configurable: true,
          enumerable: true,
          value: next,
          writable: true
        };
      }
    }
  );
  proxyCache.set(key, proxy);
  return proxy;
};
var stateProxyObj = makeStateProxy([]);
var rawCreateElement = __sol_createElement;
var rawCreateTextNode = __sol_createTextNode;
var rawSetProperty = __sol_setProperty;
var rawInsertNode = __sol_insertNode;
var rawRemoveNode = __sol_removeNode;
var rawSetText = __sol_setText;
var rawIsTextNode = __sol_isTextNode;
var rawGetFirstChild = __sol_getFirstChild;
var rawGetNextSibling = __sol_getNextSibling;
var rawGetParentNode = __sol_getParentNode;
globalThis.__sol_createElement = (tag) => wrap2(rawCreateElement(tag));
globalThis.__sol_createTextNode = (text) => wrap2(rawCreateTextNode(text));
globalThis.__sol_setProperty = (node, key, value) => rawSetProperty(unwrap(node), key, value);
globalThis.__sol_insertNode = (parent, node, anchor) => rawInsertNode(unwrap(parent), unwrap(node), unwrapOpt(anchor));
globalThis.__sol_removeNode = (parent, node) => rawRemoveNode(unwrap(parent), unwrap(node));
globalThis.__sol_setText = (node, value) => rawSetText(unwrap(node), value);
globalThis.__sol_isTextNode = (node) => rawIsTextNode(unwrap(node));
globalThis.__sol_getFirstChild = (node) => rawGetFirstChild(unwrap(node));
globalThis.__sol_getNextSibling = (node) => rawGetNextSibling(unwrap(node));
globalThis.__sol_getParentNode = (node) => rawGetParentNode(unwrap(node));
var applyStatePatch = (path, value) => {
  const parts = toPathParts(path);
  if (parts.length === 0) {
    const next = normalizeStateValue(value);
    const nextKeys = new Set(Object.keys(next));
    for (const key of Object.keys(stateMap)) {
      if (!nextKeys.has(key)) {
        setStateForParts([key], void 0);
      }
    }
    for (const [key, entryValue] of Object.entries(next)) {
      setStateForParts([key], entryValue);
    }
    proxyCache.clear();
    return;
  }
  setStateForParts(parts, value);
};
globalThis.state = stateProxyObj;
var runtimeState = {
  // Merge `snapshot` into the existing store rather than replacing it.
  //
  // Replacing the store would invalidate every effect already registered
  // against the previous store handle (its tracked signal dependencies
  // would point at a dead store), so post-mount state syncs would silently
  // stop firing reactive updates. Per-key writes go through the existing
  // setter, which preserves reactivity.
  __init(snapshot2) {
    const next = normalizeStateValue(snapshot2);
    if (!next || typeof next !== "object") return;
    for (const [key, value] of Object.entries(next)) {
      setStateForParts([key], value);
    }
  }
};
globalThis.__SOL_INITIAL_STATE != null && runtimeState.__init(globalThis.__SOL_INITIAL_STATE);
globalThis.__sol_state = runtimeState;
try {
  delete globalThis.__SOL_INITIAL_STATE;
} catch (_err) {
  globalThis.__SOL_INITIAL_STATE = void 0;
}
globalThis.__sol_apply_state_patch = (path, value_json) => {
  let value = null;
  try {
    value = JSON.parse(value_json);
  } catch (_err) {
    value = value_json;
  }
  applyStatePatch(path, value);
};
var syncedSlots = /* @__PURE__ */ new Map();
var syncedWrites = /* @__PURE__ */ new Map();
function syncedSlot(name) {
  let slot2 = syncedSlots.get(name);
  if (!slot2) {
    slot2 = { value: createSignal2(void 0), writable: void 0, listeners: /* @__PURE__ */ new Set() };
    syncedSlots.set(name, slot2);
  }
  return slot2;
}
function freezeSnapshot(value) {
  if (value !== null && typeof value === "object") {
    for (const child2 of Object.values(value)) freezeSnapshot(child2);
    Object.freeze(value);
  }
  return value;
}
var synced = {
  get(name) {
    return syncedSlot(name).value[0]();
  },
  set(name, value) {
    const writable = syncedSlots.get(name)?.writable;
    if (writable === void 0) throw new Error("Unknown synced value: " + name);
    if (!writable) throw new Error("Synced value is read-only: " + name);
    const json = JSON.stringify(value);
    if (json === void 0) throw new TypeError("Synced values require a JSON representation");
    syncedWrites.set(name, json);
  },
  onChange(name, listener) {
    const listeners = syncedSlot(name).listeners;
    const notify = (value, source) => listener(value, source);
    listeners.add(notify);
    return () => {
      listeners.delete(notify);
    };
  }
};
Object.assign(globalThis, {
  synced,
  __sol_publish_synced(json, source) {
    const updates = JSON.parse(json);
    const notify = [];
    for (const [name, raw, writable] of updates) {
      const slot2 = syncedSlot(name);
      const initialized = slot2.writable !== void 0;
      const value = freezeSnapshot(raw);
      slot2.writable = writable;
      slot2.value[1](() => value);
      if (initialized) {
        for (const listener of slot2.listeners) {
          notify.push(() => {
            try {
              listener(value, source);
            } catch (error) {
              console.error(error);
            }
          });
        }
      }
    }
    flush();
    for (const listener of notify) listener();
    if (notify.length > 0) flush();
  },
  __sol_take_synced_writes() {
    if (syncedWrites.size === 0) return null;
    const writes = Array.from(syncedWrites, ([name, json]) => [name, JSON.parse(json)]);
    syncedWrites.clear();
    return JSON.stringify(writes);
  },
  __sol_has_synced_writes: () => syncedWrites.size > 0
});
var runtimeEventListeners = /* @__PURE__ */ new Map();
var addRuntimeEventListener = (type, listener) => {
  if (typeof type !== "string" || typeof listener !== "function") {
    return;
  }
  let listeners = runtimeEventListeners.get(type);
  if (!listeners) {
    listeners = /* @__PURE__ */ new Set();
    runtimeEventListeners.set(type, listeners);
  }
  listeners.add(listener);
};
var removeRuntimeEventListener = (type, listener) => {
  runtimeEventListeners.get(type)?.delete(listener);
};
var dispatchRuntimeEvent = (type, payloadJson) => {
  const listeners = runtimeEventListeners.get(type);
  if (!listeners || listeners.size === 0) {
    return 0;
  }
  let detail = null;
  try {
    detail = JSON.parse(payloadJson);
  } catch (_err) {
    detail = payloadJson;
  }
  let defaultPrevented = false;
  const event = {
    type,
    detail,
    payload: detail,
    get defaultPrevented() {
      return defaultPrevented;
    },
    preventDefault() {
      defaultPrevented = true;
    }
  };
  const snapshot2 = Array.from(listeners);
  for (const listener of snapshot2) {
    try {
      listener(event);
    } catch (err) {
      globalThis.__sol_last_runtime_event_error = err instanceof Error ? err.message : String(err);
    }
  }
  return snapshot2.length;
};
globalThis.__sol_addEventListener = addRuntimeEventListener;
globalThis.__sol_removeEventListener = removeRuntimeEventListener;
globalThis.__sol_dispatch_runtime_event = dispatchRuntimeEvent;
if (typeof globalThis.addEventListener !== "function") {
  globalThis.addEventListener = addRuntimeEventListener;
}
if (typeof globalThis.removeEventListener !== "function") {
  globalThis.removeEventListener = removeRuntimeEventListener;
}
var hyphenateStyleName = (name) => name.replace(/[A-Z]/g, (match) => `-${match.toLowerCase()}`);
var styleToString = (value) => {
  if (value == null || value === false) return "";
  if (typeof value === "string") return value;
  if (typeof value !== "object") return String(value);
  return Object.entries(value).filter(([, v]) => v != null && v !== false).map(([k, v]) => `${hyphenateStyleName(k)}: ${String(v)}`).join("; ");
};
var classListToString = (value) => {
  if (value == null || value === false) return "";
  if (typeof value === "string") return value;
  if (Array.isArray(value)) return value.filter(Boolean).join(" ");
  if (typeof value !== "object") return String(value);
  return Object.entries(value).filter(([, v]) => !!v).map(([k]) => k).join(" ");
};
var applyRuntimeProperty = (node, name, value, _prev) => {
  const id = unwrap(node);
  if (name === "ref") {
    if (typeof value === "function") {
      return untrack(() => value(node));
    }
    return value;
  }
  if (name === "style") {
    value = styleToString(value);
  } else if (name === "classList") {
    name = "class";
    value = classListToString(value);
  }
  __sol_setProperty(id, name, value);
  return value;
};
var renderer = createRenderer({
  createElement: (tag) => globalThis.__sol_createElement(tag),
  createTextNode: (text) => globalThis.__sol_createTextNode(text),
  replaceText: (node, text) => __sol_setText(unwrap(node), text),
  setProperty: (node, name, value, prev) => applyRuntimeProperty(node, name, value, prev),
  insertNode: (parent, node, anchor) => __sol_insertNode(unwrap(parent), unwrap(node), unwrapOpt(anchor)),
  isTextNode: (node) => __sol_isTextNode(unwrap(node)),
  removeNode: (parent, node) => __sol_removeNode(unwrap(parent), unwrap(node)),
  getParentNode: (node) => {
    const id = __sol_getParentNode(unwrap(node));
    return id != null ? wrap2(id) : null;
  },
  getFirstChild: (node) => {
    const id = __sol_getFirstChild(unwrap(node));
    return id != null ? wrap2(id) : null;
  },
  getNextSibling: (node) => {
    const id = __sol_getNextSibling(unwrap(node));
    return id != null ? wrap2(id) : null;
  }
});
var render = (code, root) => renderer.render(code, typeof root === "number" ? wrap2(root) : root);
var mountDefault = (component, root) => {
  if (typeof component !== "function") {
    throw new TypeError("The UI entry module must default export a component function");
  }
  render(component, root);
};
globalThis.__sol_mount_default = mountDefault;
var jsxCreateElement = (tag, props, ...children2) => {
  if (typeof tag === "function") {
    return tag(
      Object.assign({}, props || {}, {
        children: children2.length <= 1 ? children2[0] : children2
      })
    );
  }
  const node = renderer.createElement(tag);
  const id = unwrap(node);
  if (props && typeof props === "object") {
    for (const key of Object.keys(props)) {
      if (key === "children") continue;
      const value = props[key];
      if (key === "ref" && typeof value === "function") {
        applyRuntimeProperty(node, key, value);
        continue;
      }
      if (typeof value === "function" && !/^on[A-Z]/.test(key)) {
        createEffect2(
          () => value(),
          (next) => applyRuntimeProperty(id, key, next)
        );
      } else {
        applyRuntimeProperty(id, key, value);
      }
    }
  }
  const appendReactive = (getter) => {
    let prevInsertedIds = [];
    let prevWasSingleText = false;
    const isSimpleText = (v) => v != null && v !== false && v !== true && !Array.isArray(v) && typeof v !== "object";
    createEffect2(getter, (value) => {
      if (prevWasSingleText && prevInsertedIds.length === 1 && isSimpleText(value)) {
        globalThis.__sol_setText(prevInsertedIds[0], String(value));
        return;
      }
      for (const childId2 of prevInsertedIds) {
        try {
          __sol_removeNode(id, childId2);
        } catch (_) {
        }
      }
      prevInsertedIds = [];
      prevWasSingleText = false;
      const insertOne = (child2) => {
        if (child2 == null || child2 === false || child2 === true) return;
        if (Array.isArray(child2)) {
          for (const c of child2) insertOne(c);
          return;
        }
        let childId2;
        if (typeof child2 === "object" && typeof child2.__solId === "number") {
          childId2 = child2.__solId;
        } else if (typeof child2 === "number" && Number.isInteger(child2)) {
          childId2 = child2;
        } else {
          childId2 = globalThis.__sol_createTextNode(String(child2));
        }
        __sol_insertNode(id, childId2, null);
        prevInsertedIds.push(childId2);
      };
      insertOne(value);
      if (prevInsertedIds.length === 1 && isSimpleText(value)) {
        prevWasSingleText = true;
      }
    });
  };
  const append2 = (child2) => {
    if (child2 == null || child2 === false || child2 === true) return;
    if (Array.isArray(child2)) {
      for (const c of child2) append2(c);
      return;
    }
    if (typeof child2 === "object" && typeof child2.__solId === "number") {
      __sol_insertNode(id, child2.__solId, null);
      return;
    }
    if (typeof child2 === "number" && Number.isInteger(child2)) {
      __sol_insertNode(id, child2, null);
      return;
    }
    if (typeof child2 === "function") {
      appendReactive(child2);
      return;
    }
    const textId = globalThis.__sol_createTextNode(String(child2));
    __sol_insertNode(id, textId, null);
  };
  for (const child2 of children2) append2(child2);
  return node;
};
var createComponent2 = renderer.createComponent;
var createElement = jsxCreateElement;
var createTextNode = renderer.createTextNode;
var effect3 = renderer.effect;
var insertNode = renderer.insertNode;
var insert = renderer.insert;
var memo2 = renderer.memo;
var spread = renderer.spread;
var setProp = renderer.setProp;
var mergeProps = renderer.mergeProps;
var use = renderer.use;
export {
  DataGrid,
  Errored,
  For,
  Loading,
  Match,
  Repeat,
  Reveal,
  Show,
  Switch,
  TreeView,
  VirtualGrid,
  VirtualList,
  bindKeyboardChat,
  createComponent2 as createComponent,
  createEffect2 as createEffect,
  createElement,
  createMemo2 as createMemo,
  createSignal2 as createSignal,
  createStore2 as createStore,
  createTextNode,
  effect3 as effect,
  flush,
  insert,
  insertNode,
  keyboardStyle,
  memo2 as memo,
  mergeProps,
  onCleanup,
  setProp,
  spread,
  synced,
  untrack,
  use,
  useKeyboard
};
