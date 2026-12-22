import { getProcessDetail, verifySignature } from '../ipc';
import {
  extractErrorMessage,
  formatTime,
  processKeyId,
  unavailableText,
  type ProcessKey,
  type ProcessRecord,
  type QuickDetail,
  type SignatureInfo
} from '../types';
import { processStore } from './processes.svelte';

class SelectionStore {
  selectedId = $state<string | null>(null);
  selectedKey = $state<ProcessKey | null>(null);
  pinnedRecord = $state<ProcessRecord | null>(null);
  exitedAtMs = $state<number | null>(null);

  detail = $state<QuickDetail | null>(null);
  detailLoading = $state(false);
  detailError = $state<string | null>(null);

  signature = $state<SignatureInfo | null>(null);
  signatureLoading = $state(false);
  signatureError = $state<string | null>(null);

  announcement = $state('');

  private requestToken = 0;

  announce(message: string): void {
    this.announcement = '';
    // Re-assign on next tick so screen readers announce repeated messages
    queueMicrotask(() => {
      this.announcement = message;
    });
  }

  get currentRecord(): ProcessRecord | null {
    if (!this.selectedId) return null;
    return processStore.getProcess(this.selectedId) ?? this.pinnedRecord;
  }

  select(proc: ProcessRecord): void {
    const id = processKeyId(proc.key);
    if (this.selectedId === id && !this.exitedAtMs) return;
    this.selectedId = id;
    this.selectedKey = proc.key;
    this.pinnedRecord = proc;
    this.exitedAtMs = null;
    this.signature = null;
    this.signatureError = null;
    void this.fetchDetail(proc.key);
  }

  async fetchDetail(key: ProcessKey): Promise<void> {
    const token = ++this.requestToken;
    this.detailLoading = true;
    this.detailError = null;
    try {
      const detail = await getProcessDetail(key);
      if (token !== this.requestToken) return;
      this.detail = detail;
      if (detail.signature?.status === 'available') {
        this.signature = detail.signature.value;
      }
    } catch (err) {
      if (token !== this.requestToken) return;
      this.detailError = extractErrorMessage(err, 'Could not load process details.');
    } finally {
      if (token === this.requestToken) {
        this.detailLoading = false;
      }
    }
  }

  async checkSignature(): Promise<void> {
    if (!this.selectedKey) return;
    const key = this.selectedKey;
    const id = processKeyId(key);
    this.signatureLoading = true;
    this.signatureError = null;
    try {
      const field = await verifySignature(key);
      if (this.selectedId !== id) return;
      if (field.status === 'available') {
        this.signature = field.value;
        this.signatureError = null;
      } else {
        this.signature = null;
        this.signatureError = unavailableText(field.value);
      }
      this.announce('Signature check completed.');
    } catch (err) {
      if (this.selectedId !== id) return;
      this.signatureError = extractErrorMessage(err, 'Could not check the signature.');
    } finally {
      this.signatureLoading = false;
    }
  }

  handleProcessRemoved(removedIds: string[], removedAtMs: number): void {
    if (!this.selectedId) return;
    if (removedIds.includes(this.selectedId) && this.exitedAtMs === null) {
      this.exitedAtMs = removedAtMs;
      const name = this.pinnedRecord?.name ?? `PID ${this.selectedKey?.pid ?? ''}`;
      this.announce(`${name} exited at ${formatTime(removedAtMs)}.`);
    }
  }

  syncPinnedSnapshot(): void {
    if (!this.selectedId || this.exitedAtMs !== null) return;
    const live = processStore.getProcess(this.selectedId);
    if (live) {
      this.pinnedRecord = live;
    }
  }

  clear(): void {
    this.selectedId = null;
    this.selectedKey = null;
    this.pinnedRecord = null;
    this.exitedAtMs = null;
    this.detail = null;
    this.signature = null;
    this.detailError = null;
    this.signatureError = null;
  }
}

export const selectionStore = new SelectionStore();
