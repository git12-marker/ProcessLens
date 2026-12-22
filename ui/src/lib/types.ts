export type UnavailableReason =
  | {
      reason:
        | 'accessDenied'
        | 'protectedProcess'
        | 'processExited'
        | 'requiresAdmin'
        | 'awaitingNextSample'
        | 'notCollectedInThisVersion'
        | 'notSupportedOnThisSystem'
        | 'monitoringDisabled'
        | 'timeout'
        | 'chainNotCached';
    }
  | { reason: 'osError'; code: number };

export type Field<T> =
  | { status: 'available'; value: T }
  | { status: 'unavailable'; value: UnavailableReason };

export interface ProcessKey {
  pid: number;
  creationTimeMs: number | null;
}

export interface ProcessRecord {
  key: ProcessKey;
  ppid: number;
  name: string;
  imagePath: Field<string>;
  privateWorkingSetBytes: Field<number>;
  workingSetBytes: Field<number>;
  cpuPercent: Field<number>;
  access: 'accessible' | 'accessDenied' | 'exitedDuringEnumeration';
  identityVerified: boolean;
  threadCount: number;
}

export interface RemovedRow {
  id: string;
  key: ProcessKey;
  name: string;
}

export interface MetricDelta {
  id: string;
  cpuPercent: Field<number>;
  privateWorkingSetBytes: Field<number>;
  workingSetBytes: Field<number>;
  threadCount: number;
}

export interface SnapshotDiff {
  added: ProcessRecord[];
  removed: RemovedRow[];
  topologyChanged: ProcessRecord[];
  metricsUpdated: MetricDelta[];
}

export interface Capabilities {
  platform: string;
  isElevated: boolean;
  class60Enabled: boolean;
  signatureCacheOnly: boolean;
}

export interface MonitoringDto {
  intervalMs: number | null;
  paused: boolean;
  lastSampledAtMs: number | null;
}

export interface SnapshotDto {
  schemaVersion: number;
  seq: number;
  sampledAtMs: number;
  monitoringStartedAtMs: number;
  rows: ProcessRecord[];
  capabilities: Capabilities;
  monitoring: MonitoringDto;
  lastError: string | null;
}

export interface TickDiffDto {
  schemaVersion: number;
  seq: number;
  sampledAtMs: number;
  payloadBytes: number;
  sampleDurationMs: number;
  diff: SnapshotDiff;
}

export interface ApiError {
  code: string;
  message: string;
}

export type RelationState = 'reportedByWindows' | 'inferred' | 'unavailable';

export type InferenceReason =
  | 'parentExited'
  | 'pidReused'
  | 'timestampsTooClose'
  | 'timestampsUnavailable'
  | 'cycleDetected'
  | 'staleObservation';

export interface Evidence {
  source: string;
  observedAtMs: number;
  note: string;
  limit: string;
  technicalDetail: string | null;
}

export type ElevationLevel = 'limited' | 'standard' | 'elevated' | 'system' | 'unknown';

export interface FileMetadata {
  companyName: string | null;
  productName: string | null;
  fileDescription: string | null;
  fileVersion: string | null;
}

export type SignatureStatus =
  | 'embeddedVerified'
  | 'noEmbeddedSignature'
  | 'untrustedChain'
  | 'invalid'
  | 'chainNotCached'
  | 'unavailable';

export interface SignatureInfo {
  status: SignatureStatus;
  signer: Field<string>;
  subject: string | null;
  issuer: string | null;
  checkedAtMs: number;
  cacheOnly: boolean;
  note: string;
  technicalCode: number | null;
}

export interface ParentLinkSummary {
  reportedPpid: number;
  parentKey: ProcessKey | null;
  parentName: string | null;
  state: RelationState;
  inference: InferenceReason | null;
  evidence: Evidence;
}

export interface QuickDetail {
  key: ProcessKey;
  observedAtMs: number;
  imagePath: Field<string>;
  commandLine: Field<string>;
  user: Field<string>;
  sessionId: Field<number>;
  elevation: Field<ElevationLevel>;
  parentLink: ParentLinkSummary | null;
  signature: Field<SignatureInfo> | null;
  fileMetadata: Field<FileMetadata>;
  workingSetBytes: Field<number>;
  privateWorkingSetBytes: Field<number>;
  commitBytes: Field<number>;
}

export interface ModuleEntry {
  name: string;
  path: string;
  baseAddress: number;
  sizeBytes: number;
  companyName: string | null;
}

export interface NetworkEndpoint {
  protocol: 'tcp4' | 'tcp6' | 'udp4' | 'udp6';
  localAddr: string;
  localPort: number;
  remoteAddr: string | null;
  remotePort: number | null;
  state: string | null;
}

export interface ServiceEntry {
  serviceName: string;
  displayName: string;
  state: string;
  startType: string | null;
}

export interface HubPreviewItem {
  id: string;
  primary: string;
  secondary: string | null;
}

export interface ResourceHub<T> {
  id: string;
  kind: 'modules' | 'network' | 'services';
  label: string;
  state: 'observed' | 'noneObserved' | 'notVisible';
  unavailableReason: UnavailableReason | null;
  count: number;
  checkedAtMs: number;
  previewItems: HubPreviewItem[];
  items: T[];
  edgeState: RelationState;
  evidence: Evidence;
}

export interface RoadmapOptions {
  ancestorDepth: number;
  maxChildren: number;
}

export interface RoadmapNode {
  id: string;
  kind: 'process' | 'missingParent' | 'childrenOverflow' | 'resourceHub';
  role: 'focus' | 'ancestor' | 'child' | 'overflow' | 'hub';
  key: ProcessKey | null;
  pid: number | null;
  label: string;
  subtitle: string;
  access: string | null;
  identityVerified: boolean;
  isAlive: boolean;
  exitedAtMs: number | null;
  state: RelationState;
  inference: InferenceReason | null;
  evidence: Evidence;
}

export interface RoadmapEdge {
  id: string;
  source: string;
  target: string;
  state: RelationState;
  inference: InferenceReason | null;
  label: string;
  evidence: Evidence;
}

export interface LaunchFacts {
  imagePath: Field<string>;
  commandLine: Field<string>;
  user: Field<string>;
  sessionId: Field<number>;
  startTimeMs: Field<number>;
  elevation: Field<ElevationLevel>;
  signature: Field<SignatureInfo> | null;
  fileMetadata: Field<FileMetadata>;
}

export interface RoadmapModel {
  mode: 'live' | 'paused' | 'historical';
  generatedAtMs: number;
  monitoringStartedAtMs: number;
  summarySentence: string;
  focus: RoadmapNode;
  launchFacts: LaunchFacts;
  ancestors: RoadmapNode[];
  ancestorEdges: RoadmapEdge[];
  children: RoadmapNode[];
  childEdges: RoadmapEdge[];
  totalChildrenCount: number;
  overflowChildren: RoadmapNode[];
  modulesHub: ResourceHub<ModuleEntry>;
  networkHub: ResourceHub<NetworkEndpoint>;
  servicesHub: ResourceHub<ServiceEntry>;
  limits: string[];
  canExtendAncestors: boolean;
}

export interface SettingsDto {
  theme: 'dark' | 'light' | 'system';
  density: 'compact' | 'comfortable';
  reduceMotion: boolean;
  refreshIntervalMs: number | null;
  startPaused: boolean;
  ancestorDepth: number;
  showExitedChildren: boolean;
  hideSensitiveValues: boolean;
}

export interface WhyTarget {
  title: string;
  subtitle?: string;
  state: RelationState;
  inference: InferenceReason | null;
  evidence: Evidence;
  exitedAtMs?: number | null;
}

/* ── Formatting & label helpers ── */

export function processKeyId(key: ProcessKey): string {
  return `${key.pid}:${key.creationTimeMs ?? 'unknown'}`;
}

export function extractErrorMessage(err: unknown, fallback: string): string {
  if (err instanceof Error && err.message) return err.message;
  if (typeof err === 'string' && err.trim()) return err;
  if (err && typeof err === 'object' && 'message' in err) {
    const msg = (err as { message?: unknown }).message;
    if (typeof msg === 'string' && msg.trim()) return msg;
  }
  return fallback;
}

export function formatBytes(bytes: number | null | undefined): string {
  if (bytes == null || !Number.isFinite(bytes) || bytes < 0) return '—';
  if (bytes < 1024) return `${bytes} B`;
  const kb = bytes / 1024;
  if (kb < 1024) return `${kb.toFixed(0)} KB`;
  const mb = kb / 1024;
  if (mb < 100) return `${mb.toFixed(1)} MB`;
  if (mb < 1024) return `${mb.toFixed(0)} MB`;
  const gb = mb / 1024;
  return `${gb.toFixed(2)} GB`;
}

export function formatCpu(cpu: number | null | undefined): string {
  if (cpu == null || !Number.isFinite(cpu) || cpu < 0) return '—';
  if (cpu < 0.05) return '0.0%';
  if (cpu >= 100) return '100%';
  return `${cpu.toFixed(1)}%`;
}

export function formatTime(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return '—';
  const d = new Date(ms);
  return d.toLocaleTimeString([], {
    hour: '2-digit',
    minute: '2-digit',
    second: '2-digit',
    hour12: false
  });
}

export function formatStartTime(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return '—';
  const d = new Date(ms);
  const now = new Date();
  const sameDay =
    d.getFullYear() === now.getFullYear() &&
    d.getMonth() === now.getMonth() &&
    d.getDate() === now.getDate();
  if (sameDay) {
    return d.toLocaleTimeString([], {
      hour: '2-digit',
      minute: '2-digit',
      hour12: false
    });
  }
  return d.toLocaleDateString([], {
    month: 'short',
    day: 'numeric'
  });
}

export function formatDateTime(ms: number | null | undefined): string {
  if (ms == null || !Number.isFinite(ms)) return '—';
  const d = new Date(ms);
  return `${d.toLocaleDateString([], { month: 'short', day: 'numeric' })} ${formatTime(ms)}`;
}

export function unavailableText(reason: UnavailableReason): string {
  switch (reason.reason) {
    case 'accessDenied':
      return 'Not visible — access denied';
    case 'protectedProcess':
      return 'Not visible — protected process';
    case 'processExited':
      return 'Process exited';
    case 'requiresAdmin':
      return 'Requires administrator';
    case 'awaitingNextSample':
      return 'Awaiting next sample';
    case 'notCollectedInThisVersion':
      return 'Not collected in this version';
    case 'notSupportedOnThisSystem':
      return 'Not supported on this system';
    case 'monitoringDisabled':
      return 'Monitoring paused';
    case 'timeout':
      return 'Timed out';
    case 'chainNotCached':
      return 'Certificate chain not cached offline';
    case 'osError':
      return `Not visible — OS error (${reason.code})`;
  }
}

export function inferenceLabel(reason: InferenceReason): string {
  switch (reason) {
    case 'parentExited':
      return 'parent exited';
    case 'pidReused':
      return 'PID was reused';
    case 'timestampsTooClose':
      return 'timestamps too close';
    case 'timestampsUnavailable':
      return 'start times unavailable';
    case 'cycleDetected':
      return 'cycle detected';
    case 'staleObservation':
      return 'stale observation';
  }
}

export function stateLabel(state: RelationState, inference: InferenceReason | null): string {
  if (state === 'reportedByWindows') return 'Reported by Windows';
  if (state === 'inferred') {
    return inference ? `Inferred — ${inferenceLabel(inference)}` : 'Inferred';
  }
  return 'Not visible';
}

export function elevationLabel(level: ElevationLevel): string {
  switch (level) {
    case 'limited':
      return 'Limited';
    case 'standard':
      return 'Standard';
    case 'elevated':
      return 'Elevated (admin)';
    case 'system':
      return 'System';
    case 'unknown':
      return 'Unknown';
  }
}

export function signatureStatusLabel(status: SignatureStatus): string {
  switch (status) {
    case 'embeddedVerified':
      return 'Signed (embedded)';
    case 'noEmbeddedSignature':
      return 'No embedded signature';
    case 'untrustedChain':
      return 'Untrusted certificate chain';
    case 'invalid':
      return 'Signature invalid';
    case 'chainNotCached':
      return 'Could not verify offline';
    case 'unavailable':
      return 'Not visible — file unreadable';
  }
}

export function formatBaseAddress(addr: number): string {
  return `0x${addr.toString(16).toUpperCase().padStart(12, '0')}`;
}
