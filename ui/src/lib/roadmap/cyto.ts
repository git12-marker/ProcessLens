import type { Core, ElementDefinition, StylesheetStyle } from 'cytoscape';
import type { LayoutResult } from './layout';

let colorCanvasCtx: CanvasRenderingContext2D | null = null;

function readVar(name: string, fallback: string): string {
  if (typeof window === 'undefined' || typeof document === 'undefined') return fallback;
  const val = getComputedStyle(document.documentElement).getPropertyValue(name).trim();
  return val || fallback;
}

/**
 * Resolve any CSS Color Level 4 value (including `oklch(...)`) into a canonical
 * `rgb(r, g, b)` or `rgba(r, g, b, a)` string that Cytoscape's parser accepts.
 */
function readColorVar(name: string, fallback: string): string {
  const raw = readVar(name, fallback);
  if (typeof document === 'undefined') return raw;
  try {
    if (!colorCanvasCtx) {
      const canvas = document.createElement('canvas');
      canvas.width = 1;
      canvas.height = 1;
      colorCanvasCtx = canvas.getContext('2d', { willReadFrequently: true });
    }
    const ctx = colorCanvasCtx;
    if (!ctx) return raw;
    ctx.clearRect(0, 0, 1, 1);
    ctx.fillStyle = raw;
    ctx.fillRect(0, 0, 1, 1);
    const data = ctx.getImageData(0, 0, 1, 1).data;
    const r = data[0];
    const g = data[1];
    const b = data[2];
    const a = data[3];
    if (a >= 254) {
      return `rgb(${r}, ${g}, ${b})`;
    }
    return `rgba(${r}, ${g}, ${b}, ${(a / 255).toFixed(3)})`;
  } catch {
    return raw;
  }
}

/**
 * Convert a pure LayoutResult into Cytoscape elements with preset coordinates.
 */
export function buildCytoElements(layout: LayoutResult): ElementDefinition[] {
  const elements: ElementDefinition[] = [];

  for (const node of layout.nodes) {
    const label = node.subtitle ? `${node.label}\n${node.subtitle}` : node.label;
    elements.push({
      group: 'nodes',
      data: {
        id: node.id,
        label,
        shortLabel: node.label,
        subtitle: node.subtitle,
        kind: node.kind,
        region: node.region,
        state: node.state,
        isAlive: node.isAlive ? 'true' : 'false',
        parentHubId: node.parentHubId ?? '',
        width: node.width,
        height: node.height
      },
      position: { x: node.x, y: node.y },
      grabbable: false
    });
  }

  for (const edge of layout.edges) {
    elements.push({
      group: 'edges',
      data: {
        id: edge.id,
        source: edge.source,
        target: edge.target,
        state: edge.state,
        label: edge.label
      }
    });
  }

  return elements;
}

/**
 * Build a live, theme-aware Cytoscape stylesheet by reading resolved CSS custom
 * properties from `document.documentElement` so zero literal colors live here.
 */
export function buildCytoStylesheet(): StylesheetStyle[] {
  const paper2 = readColorVar('--color-paper-2', 'canvas');
  const paper3 = readColorVar('--color-paper-3', 'canvas');
  const paperSelected = readColorVar('--color-paper-selected', 'highlight');
  const rule = readColorVar('--color-rule-strong', 'gray');
  const ink = readColorVar('--color-ink', 'canvasText');
  const ink2 = readColorVar('--color-ink-2', 'gray');
  const signal = readColorVar('--color-signal', 'accentColor');
  const reported = readColorVar('--color-reported', 'green');
  const inferred = readColorVar('--color-inferred', 'orange');
  const unavailable = readColorVar('--color-unavailable', 'gray');
  const exited = readColorVar('--color-exited', 'gray');
  const fontSans = readVar('--font-sans', 'sans-serif');

  return [
    {
      selector: 'node',
      style: {
        shape: 'round-rectangle',
        width: 'data(width)',
        height: 'data(height)',
        'background-color': paper2,
        'border-width': 1,
        'border-color': rule,
        color: ink,
        label: 'data(label)',
        'font-family': fontSans,
        'font-size': 12.5,
        'text-wrap': 'wrap',
        'text-max-width': '164px',
        'text-valign': 'center',
        'text-halign': 'center',
        'line-height': 1.32,
        padding: '4px'
      }
    },
    {
      selector: 'node[kind = "focus"]',
      style: {
        'background-color': paperSelected,
        'border-width': 2,
        'border-color': signal,
        'font-size': 12.5,
        'font-weight': 600,
        'text-max-width': '204px'
      }
    },
    {
      selector: 'node[kind = "ancestor"], node[kind = "child"]',
      style: {
        'background-color': paper2,
        'border-color': reported,
        'border-width': 1.5
      }
    },
    {
      selector: 'node[kind = "ghost"]',
      style: {
        'background-color': paper3,
        'border-color': inferred,
        'border-style': 'dashed',
        'border-width': 1.5,
        color: ink
      }
    },
    {
      selector: 'node[kind = "hub"]',
      style: {
        'background-color': paper3,
        'border-color': rule,
        'border-width': 1.5,
        'font-weight': 600
      }
    },
    {
      selector: 'node[kind = "hub"][state = "unavailable"]',
      style: {
        'border-color': unavailable,
        'border-style': 'dotted',
        color: ink2
      }
    },
    {
      selector: 'node[kind = "overflow"]',
      style: {
        'background-color': paper3,
        'border-color': signal,
        'border-style': 'dashed',
        'border-width': 1,
        'font-size': 11,
        color: signal
      }
    },
    {
      selector: 'node[kind = "hubItem"]',
      style: {
        'background-color': paper2,
        'border-color': rule,
        'border-width': 1,
        'font-size': 10,
        'text-max-width': '140px'
      }
    },
    {
      selector: 'node[isAlive = "false"]',
      style: {
        opacity: 0.72,
        'border-color': exited,
        'border-style': 'dashed'
      }
    },
    {
      selector: 'node.selected-node',
      style: {
        'border-color': signal,
        'border-width': 2.5
      }
    },
    {
      selector: 'node.search-match',
      style: {
        'border-color': inferred,
        'border-width': 2.5
      }
    },
    {
      selector: 'node.dimmed',
      style: {
        opacity: 0.3
      }
    },
    {
      selector: 'edge',
      style: {
        width: 1.5,
        'curve-style': 'bezier',
        'line-color': reported,
        'target-arrow-color': reported,
        'target-arrow-shape': 'triangle',
        'arrow-scale': 0.85,
        opacity: 0.88
      }
    },
    {
      selector: 'edge[state = "inferred"]',
      style: {
        'line-style': 'dashed',
        'line-color': inferred,
        'target-arrow-color': inferred
      }
    },
    {
      selector: 'edge[state = "unavailable"]',
      style: {
        'line-style': 'dotted',
        'line-color': unavailable,
        'target-arrow-color': unavailable
      }
    },
    {
      selector: 'edge.highlighted',
      style: {
        width: 2.4,
        opacity: 1
      }
    },
    {
      selector: 'edge.dimmed',
      style: {
        opacity: 0.16
      }
    }
  ];
}

/**
 * Update node labels in place for live metric updates without changing coordinates.
 */
export function updateCytoMetricLabels(cy: Core, layout: LayoutResult): void {
  cy.batch(() => {
    for (const node of layout.nodes) {
      const ele = cy.getElementById(node.id);
      if (ele.length === 0) continue;
      const nextLabel = node.subtitle ? `${node.label}\n${node.subtitle}` : node.label;
      if (ele.data('label') !== nextLabel) {
        ele.data('label', nextLabel);
        ele.data('subtitle', node.subtitle);
      }
      ele.data('isAlive', node.isAlive ? 'true' : 'false');
    }
  });
}
