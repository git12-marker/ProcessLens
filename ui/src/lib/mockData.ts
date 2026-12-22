import {
  formatTime,
  processKeyId,
  type ElevationLevel,
  type Field,
  type FileMetadata,
  type ModuleEntry,
  type NetworkEndpoint,
  type ProcessKey,
  type ProcessRecord,
  type QuickDetail,
  type RoadmapEdge,
  type RoadmapModel,
  type RoadmapNode,
  type RoadmapOptions,
  type ServiceEntry,
  type SettingsDto,
  type SignatureInfo,
  type SnapshotDto,
  type TickDiffDto,
  type UnavailableReason
} from './types';

function ok<T>(value: T): Field<T> {
  return { status: 'available', value };
}

function na<T>(reason: UnavailableReason): Field<T> {
  return { status: 'unavailable', value: reason };
}

const NOW = Date.now();
const MIN = 60_000;
const HOUR = 60 * MIN;

export const DEFAULT_SETTINGS: SettingsDto = {
  theme: 'dark',
  density: 'compact',
  reduceMotion: false,
  refreshIntervalMs: 1000,
  startPaused: false,
  ancestorDepth: 5,
  showExitedChildren: true,
  hideSensitiveValues: false
};

let mockSettings: SettingsDto = { ...DEFAULT_SETTINGS };
let mockSeq = 1;
let mockMonitoringStartedAt = NOW - 14 * MIN;

const MOCK_ROWS_BASE: ProcessRecord[] = [
  {
    key: { pid: 4, creationTimeMs: NOW - 6 * HOUR },
    ppid: 0,
    name: 'System',
    imagePath: na({ reason: 'protectedProcess' }),
    privateWorkingSetBytes: ok(180 * 1024),
    workingSetBytes: ok(184 * 1024),
    cpuPercent: ok(0.3),
    access: 'accessDenied',
    identityVerified: false,
    threadCount: 184
  },
  {
    key: { pid: 708, creationTimeMs: NOW - 6 * HOUR + 2000 },
    ppid: 4,
    name: 'wininit.exe',
    imagePath: na({ reason: 'accessDenied' }),
    privateWorkingSetBytes: ok(4.2 * 1024 * 1024),
    workingSetBytes: ok(8.4 * 1024 * 1024),
    cpuPercent: ok(0.0),
    access: 'accessDenied',
    identityVerified: true,
    threadCount: 3
  },
  {
    key: { pid: 824, creationTimeMs: NOW - 6 * HOUR + 3500 },
    ppid: 708,
    name: 'services.exe',
    imagePath: na({ reason: 'accessDenied' }),
    privateWorkingSetBytes: ok(11.4 * 1024 * 1024),
    workingSetBytes: ok(19.2 * 1024 * 1024),
    cpuPercent: ok(0.1),
    access: 'accessDenied',
    identityVerified: true,
    threadCount: 14
  },
  {
    key: { pid: 1480, creationTimeMs: NOW - 6 * HOUR + 6000 },
    ppid: 824,
    name: 'svchost.exe',
    imagePath: ok('C:\\Windows\\System32\\svchost.exe'),
    privateWorkingSetBytes: ok(38.6 * 1024 * 1024),
    workingSetBytes: ok(76.2 * 1024 * 1024),
    cpuPercent: ok(0.6),
    access: 'accessible',
    identityVerified: true,
    threadCount: 22
  },
  {
    key: { pid: 3104, creationTimeMs: NOW - 6 * HOUR + 9000 },
    ppid: 824,
    name: 'MsMpEng.exe',
    imagePath: na({ reason: 'protectedProcess' }),
    privateWorkingSetBytes: ok(284 * 1024 * 1024),
    workingSetBytes: ok(342 * 1024 * 1024),
    cpuPercent: ok(1.9),
    access: 'accessDenied',
    identityVerified: false,
    threadCount: 54
  },
  {
    key: { pid: 4120, creationTimeMs: NOW - 4 * HOUR },
    ppid: 1204, // exited userinit.exe
    name: 'explorer.exe',
    imagePath: ok('C:\\Windows\\explorer.exe'),
    privateWorkingSetBytes: ok(98 * 1024 * 1024),
    workingSetBytes: ok(214 * 1024 * 1024),
    cpuPercent: ok(0.4),
    access: 'accessible',
    identityVerified: true,
    threadCount: 68
  },
  {
    key: { pid: 5512, creationTimeMs: NOW - 28 * MIN },
    ppid: 4120,
    name: 'pwsh.exe',
    imagePath: ok('C:\\Program Files\\PowerShell\\7\\pwsh.exe'),
    privateWorkingSetBytes: ok(64 * 1024 * 1024),
    workingSetBytes: ok(118 * 1024 * 1024),
    cpuPercent: ok(1.2),
    access: 'accessible',
    identityVerified: true,
    threadCount: 19
  },
  {
    key: { pid: 7820, creationTimeMs: NOW - 6 * MIN },
    ppid: 5512,
    name: 'git.exe',
    imagePath: ok('C:\\Program Files\\Git\\mingw64\\bin\\git.exe'),
    privateWorkingSetBytes: ok(12.4 * 1024 * 1024),
    workingSetBytes: ok(24.1 * 1024 * 1024),
    cpuPercent: ok(0.2),
    access: 'accessible',
    identityVerified: true,
    threadCount: 7
  },
  {
    key: { pid: 6240, creationTimeMs: NOW - 90 * MIN },
    ppid: 4120,
    name: 'Code.exe',
    imagePath: ok('C:\\Users\\alice\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe'),
    privateWorkingSetBytes: ok(268 * 1024 * 1024),
    workingSetBytes: ok(410 * 1024 * 1024),
    cpuPercent: ok(3.4),
    access: 'accessible',
    identityVerified: true,
    threadCount: 44
  },
  // 11 children for Code.exe to exercise 8 visible + "+3 more" overflow
  ...[
    { pid: 6301, label: 'Code.exe', offset: 89 * MIN, cpu: 0.3, mem: 64 },
    { pid: 6314, label: 'Code.exe', offset: 89 * MIN - 5000, cpu: 1.8, mem: 312 },
    { pid: 6328, label: 'Code.exe', offset: 88 * MIN, cpu: 0.6, mem: 148 },
    { pid: 6340, label: 'Code.exe', offset: 87 * MIN, cpu: 0.1, mem: 52 },
    { pid: 6355, label: 'rg.exe', offset: 85 * MIN, cpu: 0.9, mem: 34 },
    { pid: 6372, label: 'node.exe', offset: 84 * MIN, cpu: 0.5, mem: 196 },
    { pid: 6391, label: 'conhost.exe', offset: 83 * MIN, cpu: 0.0, mem: 11 },
    { pid: 6410, label: 'rust-analyzer.exe', offset: 82 * MIN, cpu: 4.1, mem: 820 },
    { pid: 6425, label: 'typescript-language-server.exe', offset: 80 * MIN, cpu: 1.1, mem: 245 },
    { pid: 6442, label: 'eslint_d.exe', offset: 78 * MIN, cpu: 0.2, mem: 108 },
    { pid: 6468, label: 'CodeHelper.exe', offset: 75 * MIN, cpu: 0.0, mem: 28 }
  ].map((c) => ({
    key: { pid: c.pid, creationTimeMs: NOW - c.offset },
    ppid: 6240,
    name: c.label,
    imagePath: ok(`C:\\Users\\alice\\AppData\\Local\\Programs\\Microsoft VS Code\\${c.label}`),
    privateWorkingSetBytes: ok(c.mem * 1024 * 1024),
    workingSetBytes: ok(c.mem * 1.35 * 1024 * 1024),
    cpuPercent: ok(c.cpu),
    access: 'accessible' as const,
    identityVerified: true,
    threadCount: 12
  })),
  {
    key: { pid: 9032, creationTimeMs: NOW - 3 * HOUR },
    ppid: 4120,
    name: 'chrome.exe',
    imagePath: ok('C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'),
    privateWorkingSetBytes: ok(420 * 1024 * 1024),
    workingSetBytes: ok(680 * 1024 * 1024),
    cpuPercent: ok(7.8),
    access: 'accessible',
    identityVerified: true,
    threadCount: 52
  },
  {
    key: { pid: 9104, creationTimeMs: NOW - 175 * MIN },
    ppid: 9032,
    name: 'chrome.exe',
    imagePath: ok('C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'),
    privateWorkingSetBytes: ok(318 * 1024 * 1024),
    workingSetBytes: ok(422 * 1024 * 1024),
    cpuPercent: ok(4.2),
    access: 'accessible',
    identityVerified: true,
    threadCount: 28
  },
  {
    key: { pid: 9152, creationTimeMs: NOW - 160 * MIN },
    ppid: 9032,
    name: 'chrome.exe',
    imagePath: ok('C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe'),
    privateWorkingSetBytes: ok(188 * 1024 * 1024),
    workingSetBytes: ok(260 * 1024 * 1024),
    cpuPercent: ok(1.6),
    access: 'accessible',
    identityVerified: true,
    threadCount: 18
  },
  // PID reuse demo: helper-orphan claims PPID 9988, but PID 9988 started AFTER helper-orphan
  {
    key: { pid: 9988, creationTimeMs: NOW - 3 * MIN },
    ppid: 4120,
    name: 'newer-tool.exe',
    imagePath: ok('C:\\Tools\\newer-tool.exe'),
    privateWorkingSetBytes: ok(18 * 1024 * 1024),
    workingSetBytes: ok(31 * 1024 * 1024),
    cpuPercent: ok(0.1),
    access: 'accessible',
    identityVerified: true,
    threadCount: 6
  },
  {
    key: { pid: 11240, creationTimeMs: NOW - 42 * MIN },
    ppid: 9988,
    name: 'build-watcher.exe',
    imagePath: ok('C:\\Users\\alice\\dev\\tools\\build-watcher.exe'),
    privateWorkingSetBytes: ok(29 * 1024 * 1024),
    workingSetBytes: ok(48 * 1024 * 1024),
    cpuPercent: ok(0.5),
    access: 'accessible',
    identityVerified: true,
    threadCount: 9
  },
  // Missing parent demo
  {
    key: { pid: 11880, creationTimeMs: NOW - 19 * MIN },
    ppid: 44222,
    name: 'log-collector.exe',
    imagePath: ok('C:\\Users\\alice\\dev\\tools\\log-collector.exe'),
    privateWorkingSetBytes: ok(16 * 1024 * 1024),
    workingSetBytes: ok(27 * 1024 * 1024),
    cpuPercent: ok(0.2),
    access: 'accessible',
    identityVerified: true,
    threadCount: 5
  },
  {
    key: { pid: 12104, creationTimeMs: NOW - 12 * MIN },
    ppid: 4120,
    name: 'WindowsTerminal.exe',
    imagePath: ok('C:\\Program Files\\WindowsApps\\Microsoft.WindowsTerminal\\WindowsTerminal.exe'),
    privateWorkingSetBytes: ok(94 * 1024 * 1024),
    workingSetBytes: ok(162 * 1024 * 1024),
    cpuPercent: ok(0.7),
    access: 'accessible',
    identityVerified: true,
    threadCount: 24
  },
  {
    key: { pid: 12440, creationTimeMs: NOW - 8 * MIN },
    ppid: 4120,
    name: 'notepad.exe',
    imagePath: ok('C:\\Windows\\System32\\notepad.exe'),
    privateWorkingSetBytes: ok(14 * 1024 * 1024),
    workingSetBytes: ok(29 * 1024 * 1024),
    cpuPercent: ok(0.0),
    access: 'accessible',
    identityVerified: true,
    threadCount: 4
  }
];

let mockRows: ProcessRecord[] = MOCK_ROWS_BASE.map((r) => ({ ...r }));

const MOCK_MODULES: ModuleEntry[] = [
  { name: 'ntdll.dll', path: 'C:\\Windows\\System32\\ntdll.dll', baseAddress: 0x7ffb9c210000, sizeBytes: 2_183_168, companyName: 'Microsoft Corporation' },
  { name: 'KERNEL32.DLL', path: 'C:\\Windows\\System32\\KERNEL32.DLL', baseAddress: 0x7ffb9b120000, sizeBytes: 794_624, companyName: 'Microsoft Corporation' },
  { name: 'KERNELBASE.dll', path: 'C:\\Windows\\System32\\KERNELBASE.dll', baseAddress: 0x7ffb99840000, sizeBytes: 3_620_864, companyName: 'Microsoft Corporation' },
  { name: 'ucrtbase.dll', path: 'C:\\Windows\\System32\\ucrtbase.dll', baseAddress: 0x7ffb99500000, sizeBytes: 1_122_304, companyName: 'Microsoft Corporation' },
  { name: 'ADVAPI32.dll', path: 'C:\\Windows\\System32\\ADVAPI32.dll', baseAddress: 0x7ffb9b940000, sizeBytes: 716_800, companyName: 'Microsoft Corporation' },
  { name: 'WS2_32.dll', path: 'C:\\Windows\\System32\\WS2_32.dll', baseAddress: 0x7ffb9b420000, sizeBytes: 462_848, companyName: 'Microsoft Corporation' },
  { name: 'CRYPT32.dll', path: 'C:\\Windows\\System32\\CRYPT32.dll', baseAddress: 0x7ffb99210000, sizeBytes: 1_466_368, companyName: 'Microsoft Corporation' },
  { name: 'bcrypt.dll', path: 'C:\\Windows\\System32\\bcrypt.dll', baseAddress: 0x7ffb98d50000, sizeBytes: 163_840, companyName: 'Microsoft Corporation' },
  { name: 'libcurl-4.dll', path: 'C:\\Program Files\\Git\\mingw64\\bin\\libcurl-4.dll', baseAddress: 0x7ffb6a100000, sizeBytes: 842_000, companyName: 'The curl library' },
  { name: 'libssl-3-x64.dll', path: 'C:\\Program Files\\Git\\mingw64\\bin\\libssl-3-x64.dll', baseAddress: 0x7ffb69800000, sizeBytes: 980_000, companyName: 'The OpenSSL Project' },
  { name: 'libcrypto-3-x64.dll', path: 'C:\\Program Files\\Git\\mingw64\\bin\\libcrypto-3-x64.dll', baseAddress: 0x7ffb68400000, sizeBytes: 4_840_000, companyName: 'The OpenSSL Project' },
  { name: 'zlib1.dll', path: 'C:\\Program Files\\Git\\mingw64\\bin\\zlib1.dll', baseAddress: 0x7ffb68120000, sizeBytes: 128_000, companyName: 'zlib' },
  { name: 'libiconv-2.dll', path: 'C:\\Program Files\\Git\\mingw64\\bin\\libiconv-2.dll', baseAddress: 0x7ffb67c10000, sizeBytes: 1_056_000, companyName: 'GNU' },
  { name: 'libintl-8.dll', path: 'C:\\Program Files\\Git\\mingw64\\bin\\libintl-8.dll', baseAddress: 0x7ffb67a40000, sizeBytes: 147_456, companyName: 'GNU' },
  { name: 'msvcp140.dll', path: 'C:\\Windows\\System32\\msvcp140.dll', baseAddress: 0x7ffb8f100000, sizeBytes: 577_536, companyName: 'Microsoft Corporation' },
  { name: 'vcruntime140.dll', path: 'C:\\Windows\\System32\\vcruntime140.dll', baseAddress: 0x7ffb8f050000, sizeBytes: 118_784, companyName: 'Microsoft Corporation' }
];

const MOCK_SERVICES_SVCHOST: ServiceEntry[] = [
  { serviceName: 'Dhcp', displayName: 'DHCP Client', state: 'Running', startType: 'Automatic' },
  { serviceName: 'Dnscache', displayName: 'DNS Client', state: 'Running', startType: 'Automatic' },
  { serviceName: 'WinHttpAutoProxySvc', displayName: 'WinHTTP Web Proxy Auto-Discovery Service', state: 'Running', startType: 'Manual' },
  { serviceName: 'lmhosts', displayName: 'TCP/IP NetBIOS Helper', state: 'Running', startType: 'Manual' }
];

function findRow(key: ProcessKey): ProcessRecord | undefined {
  return (
    mockRows.find((r) => r.key.pid === key.pid && r.key.creationTimeMs === key.creationTimeMs) ??
    mockRows.find((r) => r.key.pid === key.pid)
  );
}

function commandLineFor(row: ProcessRecord): Field<string> {
  if (row.access !== 'accessible') {
    return na({ reason: row.key.pid === 4 || row.key.pid === 3104 ? 'protectedProcess' : 'accessDenied' });
  }
  switch (row.name) {
    case 'git.exe':
      return ok('git fetch origin --prune');
    case 'pwsh.exe':
      return ok('"C:\\Program Files\\PowerShell\\7\\pwsh.exe" -NoLogo -WorkingDirectory C:\\Users\\alice\\dev\\ProcessLens');
    case 'explorer.exe':
      return ok('C:\\Windows\\Explorer.EXE');
    case 'Code.exe':
      return ok('"C:\\Users\\alice\\AppData\\Local\\Programs\\Microsoft VS Code\\Code.exe" . --token=demo-redacted-value');
    case 'chrome.exe':
      return ok('"C:\\Program Files\\Google\\Chrome\\Application\\chrome.exe" --profile-directory=Default');
    case 'svchost.exe':
      return ok('C:\\Windows\\system32\\svchost.exe -k LocalServiceNetworkRestricted -p');
    default:
      return row.imagePath.status === 'available'
        ? ok(`"${row.imagePath.value}"`)
        : na({ reason: 'accessDenied' });
  }
}

function metadataFor(row: ProcessRecord): Field<FileMetadata> {
  if (row.access !== 'accessible') {
    return na({ reason: row.key.pid === 4 || row.key.pid === 3104 ? 'protectedProcess' : 'accessDenied' });
  }
  if (row.name === 'git.exe') {
    return ok({
      companyName: 'The Git Development Community',
      productName: 'Git for Windows',
      fileDescription: 'Git distributed version control',
      fileVersion: '2.47.1.windows.1'
    });
  }
  if (row.name === 'pwsh.exe') {
    return ok({
      companyName: 'Microsoft Corporation',
      productName: 'PowerShell',
      fileDescription: 'PowerShell 7 host',
      fileVersion: '7.5.0'
    });
  }
  if (row.name === 'chrome.exe') {
    return ok({
      companyName: 'Google LLC',
      productName: 'Google Chrome',
      fileDescription: 'Google Chrome',
      fileVersion: '131.0.6778.140'
    });
  }
  if (row.name === 'Code.exe' || row.name === 'CodeHelper.exe') {
    return ok({
      companyName: 'Microsoft Corporation',
      productName: 'Visual Studio Code',
      fileDescription: 'Visual Studio Code',
      fileVersion: '1.96.2'
    });
  }
  if (row.name === 'build-watcher.exe' || row.name === 'log-collector.exe') {
    return ok({
      companyName: null,
      productName: row.name,
      fileDescription: 'Local developer helper',
      fileVersion: '0.2.0'
    });
  }
  return ok({
    companyName: 'Microsoft Corporation',
    productName: 'Microsoft Windows Operating System',
    fileDescription: row.name,
    fileVersion: '10.0.22631.4602'
  });
}

function elevationFor(row: ProcessRecord): Field<ElevationLevel> {
  if (row.key.pid === 4 || row.key.pid === 708 || row.key.pid === 824 || row.key.pid === 3104) {
    return ok('system');
  }
  if (row.name === 'svchost.exe') return ok('system');
  return ok('standard');
}

function signatureFor(row: ProcessRecord): SignatureInfo {
  const checkedAtMs = Date.now();
  if (row.access !== 'accessible') {
    return {
      status: 'unavailable',
      signer: na({ reason: row.key.pid === 3104 ? 'protectedProcess' : 'accessDenied' }),
      subject: null,
      issuer: null,
      checkedAtMs,
      cacheOnly: true,
      note: 'The executable could not be read under current permissions.',
      technicalCode: 5
    };
  }
  if (row.name === 'build-watcher.exe') {
    return {
      status: 'noEmbeddedSignature',
      signer: na({ reason: 'notSupportedOnThisSystem' }),
      subject: null,
      issuer: null,
      checkedAtMs,
      cacheOnly: true,
      note: 'No embedded Authenticode signature found. Catalog signatures are not checked in v0.1.0.',
      technicalCode: -2146762496
    };
  }
  if (row.name === 'log-collector.exe') {
    return {
      status: 'chainNotCached',
      signer: na({ reason: 'chainNotCached' }),
      subject: 'CN=Internal Dev Signing',
      issuer: 'CN=Local Dev Root CA',
      checkedAtMs,
      cacheOnly: true,
      note: 'The certificate chain is not in the local cache. ProcessLens does not use the network.',
      technicalCode: -2146762487
    };
  }
  const signerName =
    row.name === 'chrome.exe'
      ? 'Google LLC'
      : row.name === 'git.exe'
        ? 'Johannes Schindelin'
        : 'Microsoft Windows';
  return {
    status: 'embeddedVerified',
    signer: ok(signerName),
    subject: `CN=${signerName}`,
    issuer: 'CN=DigiCert Trusted G4 Code Signing RSA4096 SHA384',
    checkedAtMs,
    cacheOnly: true,
    note: 'Verified offline using the locally cached certificate chain.',
    technicalCode: 0
  };
}

function buildParentLink(row: ProcessRecord, observedAtMs: number): RoadmapModel['launchFacts'] extends never ? never : QuickDetail['parentLink'] {
  if (row.ppid === 0) return null;
  const parent = mockRows.find((r) => r.key.pid === row.ppid);
  const childStart = row.key.creationTimeMs;
  const parentStart = parent?.key.creationTimeMs ?? null;

  if (!parent) {
    return {
      reportedPpid: row.ppid,
      parentKey: null,
      parentName: null,
      state: 'inferred',
      inference: 'parentExited',
      evidence: {
        source: 'CreateToolhelp32Snapshot',
        observedAtMs,
        note: `The reported parent PID ${row.ppid} is not running. It likely exited before this snapshot.`,
        limit: 'Windows does not preserve exited process names or trees after termination.',
        technicalDetail: `ppid=${row.ppid} absent from snapshot`
      }
    };
  }

  if (childStart != null && parentStart != null && parentStart > childStart + 1000) {
    return {
      reportedPpid: row.ppid,
      parentKey: null,
      parentName: null,
      state: 'inferred',
      inference: 'pidReused',
      evidence: {
        source: 'Snapshot creation-time check',
        observedAtMs,
        note: `PID ${row.ppid} now belongs to ${parent.name}, which started at ${formatTime(parentStart)} — after ${row.name} started at ${formatTime(childStart)}. The original parent exited; the newer process is not shown as parent.`,
        limit: 'Windows reuses PIDs after a process exits. Comparing creation times prevents false links.',
        technicalDetail: `parentStart=${parentStart} > childStart=${childStart}`
      }
    };
  }

  return {
    reportedPpid: row.ppid,
    parentKey: parent.key,
    parentName: parent.name,
    state: 'reportedByWindows',
    inference: null,
    evidence: {
      source: 'Snapshot PPID + creation time',
      observedAtMs,
      note: `Windows reports ${parent.name} (PID ${parent.key.pid}) as the parent of ${row.name}. ${parent.name} started before this process (${formatTime(parentStart)} vs ${formatTime(childStart)}).`,
      limit: 'Windows allows a creator to specify a different parent process attribute, so this is the reported parent.',
      technicalDetail: `ppid=${parent.key.pid} deltaMs=${childStart != null && parentStart != null ? childStart - parentStart : 'na'}`
    }
  };
}

export function mockGetSnapshot(): SnapshotDto {
  const now = Date.now();
  return {
    schemaVersion: 1,
    seq: mockSeq,
    sampledAtMs: now,
    monitoringStartedAtMs: mockMonitoringStartedAt,
    rows: mockRows.map((r) => ({ ...r })),
    capabilities: {
      platform: 'windows-11-preview',
      isElevated: false,
      class60Enabled: true,
      signatureCacheOnly: true
    },
    monitoring: {
      intervalMs: mockSettings.refreshIntervalMs,
      paused: mockSettings.startPaused,
      lastSampledAtMs: now
    },
    lastError: null
  };
}

export function mockNextTick(): TickDiffDto {
  mockSeq += 1;
  const now = Date.now();
  const metricsUpdated = mockRows.slice(0, 12).map((r) => {
    const baseCpu = r.cpuPercent.status === 'available' ? r.cpuPercent.value : 0.2;
    const jitter = (Math.sin(mockSeq * 0.7 + r.key.pid) * 0.45);
    const nextCpu = Math.max(0, Number((baseCpu + jitter).toFixed(1)));
    const memBase = r.workingSetBytes.status === 'available' ? r.workingSetBytes.value : 0;
    const privBase = r.privateWorkingSetBytes.status === 'available' ? r.privateWorkingSetBytes.value : 0;
    const memDelta = Math.round(Math.cos(mockSeq * 0.5 + r.key.pid) * 512 * 1024);
    const updated: ProcessRecord = {
      ...r,
      cpuPercent: ok(nextCpu),
      workingSetBytes: ok(Math.max(128 * 1024, memBase + memDelta)),
      privateWorkingSetBytes: ok(Math.max(64 * 1024, privBase + Math.round(memDelta * 0.6)))
    };
    const idx = mockRows.findIndex((x) => processKeyId(x.key) === processKeyId(r.key));
    if (idx >= 0) mockRows[idx] = updated;
    return {
      id: processKeyId(r.key),
      cpuPercent: updated.cpuPercent,
      privateWorkingSetBytes: updated.privateWorkingSetBytes,
      workingSetBytes: updated.workingSetBytes,
      threadCount: updated.threadCount
    };
  });

  return {
    schemaVersion: 1,
    seq: mockSeq,
    sampledAtMs: now,
    payloadBytes: 1420,
    sampleDurationMs: 11,
    diff: {
      added: [],
      removed: [],
      topologyChanged: [],
      metricsUpdated
    }
  };
}

export function mockGetProcessDetail(key: ProcessKey): QuickDetail {
  const observedAtMs = Date.now();
  const row = findRow(key) ?? mockRows[0];
  const commitBase =
    row.privateWorkingSetBytes.status === 'available'
      ? Math.round(row.privateWorkingSetBytes.value * 1.24)
      : null;

  return {
    key: row.key,
    observedAtMs,
    imagePath: row.imagePath,
    commandLine: commandLineFor(row),
    user: row.access === 'accessible' ? ok('WORKSTATION\\alice') : na({ reason: 'accessDenied' }),
    sessionId: ok(row.key.pid <= 3104 ? 0 : 1),
    elevation: elevationFor(row),
    parentLink: buildParentLink(row, observedAtMs),
    signature: null,
    fileMetadata: metadataFor(row),
    workingSetBytes: row.workingSetBytes,
    privateWorkingSetBytes: row.privateWorkingSetBytes,
    commitBytes: commitBase != null ? ok(commitBase) : na({ reason: 'accessDenied' })
  };
}

export function mockVerifySignature(key: ProcessKey): Field<SignatureInfo> {
  const row = findRow(key) ?? mockRows[0];
  if (row.access === 'accessDenied') {
    return na({ reason: 'accessDenied' });
  }
  return ok(signatureFor(row));
}

export function mockGetRoadmap(key: ProcessKey, options: RoadmapOptions): RoadmapModel {
  const observedAtMs = Date.now();
  const focusRow = findRow(key) ?? mockRows.find((r) => r.name === 'git.exe') ?? mockRows[0];
  const focusId = processKeyId(focusRow.key);

  const focusNode: RoadmapNode = {
    id: focusId,
    kind: 'process',
    role: 'focus',
    key: focusRow.key,
    pid: focusRow.key.pid,
    label: focusRow.name,
    subtitle: `PID ${focusRow.key.pid} · ${focusRow.cpuPercent.status === 'available' ? `${focusRow.cpuPercent.value.toFixed(1)}%` : '—'}`,
    access: focusRow.access,
    identityVerified: focusRow.identityVerified,
    isAlive: true,
    exitedAtMs: null,
    state: 'reportedByWindows',
    inference: null,
    evidence: {
      source: 'Process snapshot',
      observedAtMs,
      note: `Currently running as PID ${focusRow.key.pid}, started at ${formatTime(focusRow.key.creationTimeMs)}.`,
      limit: 'Snapshot values reflect the latest monitoring tick only.',
      technicalDetail: `id=${focusId} threads=${focusRow.threadCount}`
    }
  };

  // Walk ancestors up to options.ancestorDepth
  const ancestors: RoadmapNode[] = [];
  const ancestorEdges: RoadmapEdge[] = [];
  const visited = new Set<string>([focusId]);
  let cursor = focusRow;
  let cursorId = focusId;
  let canExtendAncestors = false;

  for (let depth = 0; depth < options.ancestorDepth; depth++) {
    const link = buildParentLink(cursor, observedAtMs);
    if (!link) break;
    if (link.parentKey) {
      const parentId = processKeyId(link.parentKey);
      if (visited.has(parentId)) {
        const ghostId = `ghost:cycle:${cursor.ppid}`;
        ancestors.push({
          id: ghostId,
          kind: 'missingParent',
          role: 'ancestor',
          key: null,
          pid: cursor.ppid,
          label: `Cycle (PID ${cursor.ppid})`,
          subtitle: 'Cycle detected',
          access: null,
          identityVerified: false,
          isAlive: false,
          exitedAtMs: null,
          state: 'inferred',
          inference: 'cycleDetected',
          evidence: link.evidence
        });
        ancestorEdges.push({
          id: `edge:${ghostId}->${cursorId}`,
          source: ghostId,
          target: cursorId,
          state: 'inferred',
          inference: 'cycleDetected',
          label: 'Cycle detected',
          evidence: link.evidence
        });
        break;
      }
      visited.add(parentId);
      const parentRow = findRow(link.parentKey)!;
      ancestors.push({
        id: parentId,
        kind: 'process',
        role: 'ancestor',
        key: parentRow.key,
        pid: parentRow.key.pid,
        label: parentRow.name,
        subtitle: `PID ${parentRow.key.pid}`,
        access: parentRow.access,
        identityVerified: parentRow.identityVerified,
        isAlive: true,
        exitedAtMs: null,
        state: 'reportedByWindows',
        inference: null,
        evidence: link.evidence
      });
      ancestorEdges.push({
        id: `edge:${parentId}->${cursorId}`,
        source: parentId,
        target: cursorId,
        state: link.state,
        inference: link.inference,
        label: 'Reported by Windows',
        evidence: link.evidence
      });
      if (depth === options.ancestorDepth - 1 && parentRow.ppid > 0) {
        canExtendAncestors = true;
      }
      cursor = parentRow;
      cursorId = parentId;
    } else {
      const ghostId = `ghost:${cursor.ppid}:${link.inference ?? 'missing'}`;
      const isReuse = link.inference === 'pidReused';
      ancestors.push({
        id: ghostId,
        kind: 'missingParent',
        role: 'ancestor',
        key: null,
        pid: cursor.ppid,
        label: isReuse ? `PID ${cursor.ppid} reused` : `Parent PID ${cursor.ppid} exited`,
        subtitle: isReuse ? 'Original parent exited' : 'Not in snapshot',
        access: null,
        identityVerified: false,
        isAlive: false,
        exitedAtMs: null,
        state: 'inferred',
        inference: link.inference,
        evidence: link.evidence
      });
      ancestorEdges.push({
        id: `edge:${ghostId}->${cursorId}`,
        source: ghostId,
        target: cursorId,
        state: 'inferred',
        inference: link.inference,
        label: isReuse ? 'Inferred — PID was reused' : 'Inferred — parent exited',
        evidence: link.evidence
      });
      break;
    }
  }

  // Children (same snapshot, creationTime >= focusStart)
  const focusStart = focusRow.key.creationTimeMs ?? 0;
  const allChildrenRows = mockRows
    .filter((r) => r.ppid === focusRow.key.pid && (r.key.creationTimeMs ?? 0) >= focusStart - 1000 && r.key.pid !== focusRow.key.pid)
    .sort((a, b) => (a.key.creationTimeMs ?? 0) - (b.key.creationTimeMs ?? 0));

  const visibleChildRows = allChildrenRows.slice(0, options.maxChildren);
  const overflowChildRows = allChildrenRows.slice(options.maxChildren);

  const toChildNode = (r: ProcessRecord): RoadmapNode => {
    const id = processKeyId(r.key);
    return {
      id,
      kind: 'process',
      role: 'child',
      key: r.key,
      pid: r.key.pid,
      label: r.name,
      subtitle: `PID ${r.key.pid}`,
      access: r.access,
      identityVerified: r.identityVerified,
      isAlive: true,
      exitedAtMs: null,
      state: 'reportedByWindows',
      inference: null,
      evidence: {
        source: 'Snapshot PPID + creation time',
        observedAtMs,
        note: `Windows reports ${focusRow.name} (PID ${focusRow.key.pid}) as the parent of ${r.name} (PID ${r.key.pid}).`,
        limit: 'Only children alive while monitoring runs are shown. Short-lived children may be missed.',
        technicalDetail: `childPid=${r.key.pid} ppid=${focusRow.key.pid}`
      }
    };
  };

  const children = visibleChildRows.map(toChildNode);
  const overflowChildren = overflowChildRows.map(toChildNode);
  const childEdges: RoadmapEdge[] = children.map((c) => ({
    id: `edge:${focusId}->${c.id}`,
    source: focusId,
    target: c.id,
    state: 'reportedByWindows',
    inference: null,
    label: 'Reported child',
    evidence: c.evidence
  }));

  // Resource hubs
  const accessible = focusRow.access === 'accessible';
  const isProtected = focusRow.key.pid === 4 || focusRow.key.pid === 3104;

  const moduleItems: ModuleEntry[] = accessible
    ? focusRow.name === 'git.exe'
      ? MOCK_MODULES
      : MOCK_MODULES.slice(0, 12)
    : [];

  const modulesHub: RoadmapModel['modulesHub'] = accessible
    ? {
        id: `hub:modules:${focusId}`,
        kind: 'modules',
        label: 'Modules',
        state: moduleItems.length > 0 ? 'observed' : 'noneObserved',
        unavailableReason: null,
        count: moduleItems.length,
        checkedAtMs: observedAtMs,
        previewItems: moduleItems.slice(0, 12).map((m, i) => ({
          id: `mod:${focusId}:${i}:${m.name}`,
          primary: m.name,
          secondary: m.companyName
        })),
        items: moduleItems,
        edgeState: 'reportedByWindows',
        evidence: {
          source: 'EnumProcessModulesEx (LIST_MODULES_ALL)',
          observedAtMs,
          note: `Observed ${moduleItems.length} loaded module${moduleItems.length === 1 ? '' : 's'} at ${formatTime(observedAtMs)}.`,
          limit: 'Snapshot at query time; DLLs loaded or unloaded afterward are not reflected until refresh.',
          technicalDetail: `pid=${focusRow.key.pid} count=${moduleItems.length}`
        }
      }
    : {
        id: `hub:modules:${focusId}`,
        kind: 'modules',
        label: 'Modules',
        state: 'notVisible',
        unavailableReason: { reason: isProtected ? 'protectedProcess' : 'accessDenied' },
        count: 0,
        checkedAtMs: observedAtMs,
        previewItems: [],
        items: [],
        edgeState: 'unavailable',
        evidence: {
          source: 'EnumProcessModulesEx',
          observedAtMs,
          note: isProtected
            ? 'Windows blocks module enumeration on protected processes, even for administrators.'
            : 'Windows denied access to enumerate modules for this process.',
          limit: 'Standard user privileges cannot inspect elevated or system processes.',
          technicalDetail: 'ERROR_ACCESS_DENIED (5)'
        }
      };

  const netItems: NetworkEndpoint[] =
    focusRow.name === 'git.exe'
      ? [
          { protocol: 'tcp4', localAddr: '192.168.1.42', localPort: 54128, remoteAddr: '140.82.121.4', remotePort: 443, state: 'ESTABLISHED' },
          { protocol: 'tcp4', localAddr: '192.168.1.42', localPort: 54130, remoteAddr: '140.82.121.3', remotePort: 443, state: 'TIME_WAIT' }
        ]
      : focusRow.name === 'chrome.exe'
        ? [
            { protocol: 'tcp4', localAddr: '192.168.1.42', localPort: 51902, remoteAddr: '142.250.190.46', remotePort: 443, state: 'ESTABLISHED' },
            { protocol: 'tcp6', localAddr: '::1', localPort: 51910, remoteAddr: '2607:f8b0:4004:80b::200e', remotePort: 443, state: 'ESTABLISHED' },
            { protocol: 'udp4', localAddr: '0.0.0.0', localPort: 5353, remoteAddr: null, remotePort: null, state: null },
            { protocol: 'udp6', localAddr: '::', localPort: 5353, remoteAddr: null, remotePort: null, state: null }
          ]
        : focusRow.name === 'svchost.exe'
          ? [
              { protocol: 'udp4', localAddr: '0.0.0.0', localPort: 68, remoteAddr: null, remotePort: null, state: null },
              { protocol: 'udp4', localAddr: '127.0.0.1', localPort: 5355, remoteAddr: null, remotePort: null, state: null },
              { protocol: 'tcp4', localAddr: '192.168.1.42', localPort: 49674, remoteAddr: '13.107.42.14', remotePort: 443, state: 'ESTABLISHED' }
            ]
          : [];

  const networkHub: RoadmapModel['networkHub'] = {
    id: `hub:network:${focusId}`,
    kind: 'network',
    label: 'Network',
    state: netItems.length > 0 ? 'observed' : 'noneObserved',
    unavailableReason: null,
    count: netItems.length,
    checkedAtMs: observedAtMs,
    previewItems: netItems.map((n, i) => ({
      id: `net:${focusId}:${i}`,
      primary: `${n.protocol.toUpperCase()} :${n.localPort}`,
      secondary: n.remoteAddr ? `→ ${n.remoteAddr}:${n.remotePort}` : n.state ?? 'UDP'
    })),
    items: netItems,
    edgeState: 'reportedByWindows',
    evidence: {
      source: 'GetExtendedTcpTable / GetExtendedUdpTable',
      observedAtMs,
      note:
        netItems.length > 0
          ? `Observed ${netItems.length} socket endpoint${netItems.length === 1 ? '' : 's'} owned by PID ${focusRow.key.pid} at ${formatTime(observedAtMs)}.`
          : `The check succeeded at ${formatTime(observedAtMs)} and found no TCP/UDP endpoints owned by PID ${focusRow.key.pid}.`,
      limit: 'System endpoint tables are PID-keyed and can lag by seconds. UDP sockets have no remote address.',
      technicalDetail: `pid=${focusRow.key.pid} count=${netItems.length}`
    }
  };

  const svcItems: ServiceEntry[] = focusRow.name === 'svchost.exe' ? MOCK_SERVICES_SVCHOST : [];
  const servicesHub: RoadmapModel['servicesHub'] = {
    id: `hub:services:${focusId}`,
    kind: 'services',
    label: 'Services',
    state: svcItems.length > 0 ? 'observed' : 'noneObserved',
    unavailableReason: null,
    count: svcItems.length,
    checkedAtMs: observedAtMs,
    previewItems: svcItems.map((s) => ({
      id: `svc:${focusId}:${s.serviceName}`,
      primary: s.serviceName,
      secondary: s.state
    })),
    items: svcItems,
    edgeState: 'reportedByWindows',
    evidence: {
      source: 'EnumServicesStatusExW (SC_ENUM_PROCESS_INFO)',
      observedAtMs,
      note:
        svcItems.length > 1
          ? `${svcItems.length} services share this process (PID ${focusRow.key.pid}).`
          : svcItems.length === 1
            ? `1 service runs inside PID ${focusRow.key.pid}.`
            : `No Windows services map to PID ${focusRow.key.pid} at ${formatTime(observedAtMs)}.`,
      limit: 'Stopped services (PID 0) are omitted. Shared hosts map multiple services to one PID.',
      technicalDetail: `pid=${focusRow.key.pid} services=${svcItems.length}`
    }
  };

  const firstParent = ancestors[0];
  const parentSentence = !firstParent
    ? `${focusRow.name} has no reported parent process.`
    : firstParent.state === 'reportedByWindows'
      ? `${focusRow.name} was started by ${firstParent.label} (reported by Windows).`
      : firstParent.inference === 'pidReused'
        ? `${focusRow.name}’s reported parent PID ${firstParent.pid} was reused by a newer process; the original parent exited.`
        : `${focusRow.name}’s reported parent PID ${firstParent.pid} is no longer running.`;

  const childSentence =
    allChildrenRows.length === 0
      ? `No child processes observed since ${formatTime(mockMonitoringStartedAt)}.`
      : `${allChildrenRows.length} child process${allChildrenRows.length === 1 ? '' : 'es'} observed.`;

  const modSentence =
    modulesHub.state === 'notVisible'
      ? 'Modules are not visible under current permissions.'
      : modulesHub.count === 0
        ? 'No modules observed.'
        : `${modulesHub.count} modules are loaded.`;

  const netSentence =
    networkHub.count === 0
      ? 'No network endpoints observed.'
      : `${networkHub.count} network endpoint${networkHub.count === 1 ? '' : 's'} observed.`;

  const svcSentence =
    servicesHub.count === 0
      ? 'No services.'
      : `${servicesHub.count} service${servicesHub.count === 1 ? '' : 's'} hosted.`;

  return {
    mode: mockSettings.startPaused ? 'paused' : 'live',
    generatedAtMs: observedAtMs,
    monitoringStartedAtMs: mockMonitoringStartedAt,
    summarySentence: `${parentSentence} ${childSentence} ${modSentence} ${netSentence} ${svcSentence}`,
    focus: focusNode,
    launchFacts: {
      imagePath: focusRow.imagePath,
      commandLine: commandLineFor(focusRow),
      user: accessible ? ok('WORKSTATION\\alice') : na({ reason: 'accessDenied' }),
      sessionId: ok(focusRow.key.pid <= 3104 ? 0 : 1),
      startTimeMs: focusRow.key.creationTimeMs != null ? ok(focusRow.key.creationTimeMs) : na({ reason: 'accessDenied' }),
      elevation: elevationFor(focusRow),
      signature: ok(signatureFor(focusRow)),
      fileMetadata: metadataFor(focusRow)
    },
    ancestors,
    ancestorEdges,
    children,
    childEdges,
    totalChildrenCount: allChildrenRows.length,
    overflowChildren,
    modulesHub,
    networkHub,
    servicesHub,
    limits: [
      `Monitoring started at ${formatTime(mockMonitoringStartedAt)}; no history before monitoring started.`,
      'File handles and live activity: not collected in this version.',
      'Signature verification is offline and cache-only; catalog signatures are not checked in v0.1.0.'
    ],
    canExtendAncestors
  };
}

export function mockGetSettings(): SettingsDto {
  return { ...mockSettings };
}

export function mockSaveSettings(settings: SettingsDto): SettingsDto {
  mockSettings = { ...settings };
  return { ...mockSettings };
}

export function mockResetSettings(): SettingsDto {
  mockSettings = { ...DEFAULT_SETTINGS };
  return { ...mockSettings };
}
