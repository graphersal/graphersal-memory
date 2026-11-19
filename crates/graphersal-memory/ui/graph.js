// The Graph tab: the memories of the selection and the decisions between them, drawn by the
// engine's graph view (`api.graph`, EXPERIMENTAL): supersedes (newer -> older), open conflicts
// (red), narrows (project -> global) and relates_to (thin grey); colour by kind, a thick border
// for the memories every session starts with, a dashed one for imported memories, faded when
// replaced (profile.json `graph`). Sessions and facts are not shown until a memory is expanded
// (double click, or Expand on its card). The side card of a selected memory shows the whole
// memory (`memory`, read on selection), so many can be read without leaving the tab.
// `memory_neighbours` adds the sessions that wrote it
// (from their transcripts' memory tool calls), what it is about and what is about it; an
// imported memory, which no session wrote, says so. The graph never writes; the card's buttons
// do what the Memory and Conflicts tabs do (pin, settle, move, forget with a confirmation, never
// an imported memory) or open those tabs, and edit the links between memories: "Link to…" on a
// memory, then a click on the other memory, opens the link editor (relates to, replaces,
// narrows, contradicts; `set_link`); a selected link changes its kind, turns around or goes.

import { ref, shallowRef, computed, watch, onMounted, h } from 'vue';
import * as model from './model.js';
import * as gm from './graph-model.js';
import { state, init, Header, MoveDialog, forSelection, one, errorText, changed } from './shared.js';

/**
 * The link editor: `a` -> `b` with a kind (the ones the two allow), turned around with one
 * button; `instead` (a link it changes) goes in the same call. Emits `done` or `cancel`.
 */
const LinkDialog = {
  props: {
    api: { type: Object, required: true },
    a: { type: Object, required: true },
    b: { type: Object, required: true },
    label: { type: String, default: '' },
    instead: { type: String, default: '' },
  },
  emits: ['done', 'cancel'],
  setup(props, { emit }) {
    const from = ref(props.a);
    const to = ref(props.b);
    const choices = computed(() => gm.linkChoices(from.value, to.value));
    const first = () => (choices.value.find((c) => c.id === props.label && !c.disabled) || choices.value.find((c) => !c.disabled) || {}).id || '';
    const label = ref(first());
    const error = ref('');
    const busy = ref(false);
    const refused = computed(() => gm.linkRefusal(from.value, to.value));
    function turn() {
      [from.value, to.value] = [to.value, from.value];
      const chosen = choices.value.find((c) => c.id === label.value);
      if (!chosen || chosen.disabled) label.value = first();
    }
    async function save() {
      const why = gm.linkRefusal(from.value, to.value, label.value);
      if (why) { error.value = why; return; }
      busy.value = true;
      error.value = '';
      try {
        const answer = await one(props.api, 'set_link', gm.linkArgs(from.value, to.value, label.value, { instead: props.instead }));
        props.api.toast('success', `Linked: ${gm.linkTitle(from.value, to.value, label.value)}.`);
        if (answer.note) props.api.toast('warn', answer.note + (answer.edit_files ? ` (${answer.edit_files.map((f) => f.file).join(', ')})` : ''));
        changed();
        emit('done');
      } catch (err) {
        error.value = errorText(err);
      } finally {
        busy.value = false;
      }
    }
    return { from, to, choices, label, error, busy, refused, turn, save, emit };
  },
  template: `
  <div class="mem-form mem-link">
    <h3>{{ instead ? 'Change the link' : 'New link' }}</h3>
    <p v-if="refused" class="mem-error" role="alert">{{ refused }}</p>
    <template v-else>
      <p class="mem-link-ends">
        <b>{{ from.slug }}</b> <span class="muted">({{ from.scope }})</span>
        <button class="btn small" type="button" title="Turn the link around" @click="turn">⇄</button>
        <b>{{ to.slug }}</b> <span class="muted">({{ to.scope }})</span>
      </p>
      <div class="mem-link-kinds" role="radiogroup" aria-label="Kind of link">
        <label v-for="c in choices" :key="c.id" :class="{ muted: !!c.disabled }" :title="c.disabled || c.help">
          <input type="radio" name="mem-link-kind" :value="c.id" v-model="label" :disabled="!!c.disabled">
          {{ from.slug }} <b>{{ c.text }}</b> {{ to.slug }} <span class="muted">· {{ c.disabled || c.help }}</span>
        </label>
      </div>
    </template>
    <p v-if="error" class="mem-error" role="alert">{{ error }}</p>
    <p class="mem-actions">
      <button class="btn primary" type="button" :disabled="busy || !!refused || !label" @click="save">{{ instead ? 'Change' : 'Link' }}</button>
      <button class="btn" type="button" :disabled="busy" @click="emit('cancel')">Cancel</button>
    </p>
  </div>`,
};

export default {
  props: { api: { type: Object, required: true }, params: { type: Object, default: () => ({}) } },
  setup(props) {
    const graph = shallowRef({ nodes: [], edges: [] });
    const error = ref('');
    const busy = ref(false);
    const loadedFor = ref(null);
    // The memories expanded (by node id): a reload after a write expands them again.
    const expanded = new Map();
    // The selected memory node: its card shows the whole memory (`memory`, read on selection
    // and again after a reload, since a write may have changed it).
    let selectedMemory = null;
    // "Link to…": the memory a link starts from, until the next memory clicked (or Cancel).
    const linkingFrom = ref(null);
    // The open editor: {kind: 'link', a, b, label, instead} or {kind: 'move', row}.
    const dialog = shallowRef(null);
    let seq = 0;
    let fullSeq = 0;

    // A memory's weight as its size: how many other memories it is linked to (computed once per
    // graph value).
    const sizes = new WeakMap();
    function sizeOf(element, kind) {
      if (kind !== 'node' || element.label !== 'memory') return null;
      if (!sizes.has(graph.value)) sizes.set(graph.value, gm.memorySizes(graph.value));
      const size = sizes.get(graph.value).get(element.id);
      return size ? { size } : null;
    }

    async function showFull(selection) {
      if (linkingFrom.value && selection && selection.kind === 'node' && selection.label === 'memory'
        && selection.id !== linkingFrom.value.id) {
        dialog.value = { kind: 'link', a: gm.linkEnd(linkingFrom.value.row), b: gm.linkEnd(selection.data), label: 'relates_to', instead: '' };
        linkingFrom.value = null;
      }
      const mine = ++fullSeq;
      if (!selection || selection.kind !== 'node' || selection.label !== 'memory') {
        selectedMemory = null;
        return;
      }
      selectedMemory = { id: selection.id, slug: selection.data.slug, context: selection.data.context || '' };
      try {
        const answer = await one(props.api, 'memory', { slug: selectedMemory.slug, project: selectedMemory.context });
        if (mine !== fullSeq) return;
        const full = model.memoryRow(answer, state.projects, selectedMemory.context);
        graph.value = gm.withFullMemory(graph.value, selection.id, full);
      } catch (err) {
        if (mine === fullSeq) props.api.toast('error', errorText(err));
      }
    }

    async function neighbours(row) {
      const calls = gm.neighbourCalls(row, state.selection, state.projects);
      const answers = await Promise.all(calls.map(async (call) => ({
        call,
        rows: await one(props.api, 'memory_neighbours', { slug: row.slug, project: call.project }),
      })));
      return answers;
    }

    async function load() {
      const mine = ++seq;
      busy.value = true;
      error.value = '';
      try {
        await init();
        const answers = await forSelection(props.api, 'memory_graph', {}, { single: true });
        if (mine !== seq) return;
        let next = gm.memoryGraph(answers, state.projects, state.selection);
        if (loadedFor.value !== state.selection) expanded.clear();
        for (const [id, row] of expanded) {
          if (!next.nodes.some((n) => n.id === id)) {
            expanded.delete(id);
            continue;
          }
          const more = gm.neighbourGraph(await neighbours(row), state.projects, new Set(next.nodes.map((n) => n.id)));
          next = props.api.mergeGraph(next, more).graph;
        }
        if (mine !== seq) return;
        graph.value = next;
        loadedFor.value = state.selection;
        const node = selectedMemory && next.nodes.find((n) => n.id === selectedMemory.id);
        if (node) showFull({ kind: 'node', id: node.id, label: node.label, data: node.data });
        else selectedMemory = null;
      } catch (err) {
        error.value = errorText(err);
      } finally {
        if (mine === seq) busy.value = false;
      }
    }

    async function expand(selection) {
      if (selection.label !== 'memory') {
        props.api.toast('info', 'Only a memory expands: its sessions and facts are added.');
        return;
      }
      const row = selection.data;
      try {
        const answers = await neighbours(row);
        const more = gm.neighbourGraph(answers, state.projects, new Set(graph.value.nodes.map((n) => n.id)));
        const { graph: merged, added } = props.api.mergeGraph(graph.value, more);
        graph.value = merged;
        expanded.set(selection.id, row);
        props.api.toast(added.nodes.length || added.edges.length ? 'success' : 'info', added.nodes.length
          ? `Added ${added.nodes.length} ${added.nodes.length === 1 ? 'session or fact' : 'sessions and facts'} around "${row.slug}".`
          : added.edges.length
            ? `"${row.slug}" is linked to memories already shown.`
            : gm.emptyExpandText(row.slug, answers));
      } catch (err) {
        props.api.toast('error', errorText(err));
      }
    }

    async function onAction(id, selection) {
      const plan = gm.actionPlan(id, selection);
      if (!plan) return;
      if (plan.refused) {
        props.api.toast('warn', plan.refused);
        return;
      }
      if (plan.navigate) {
        props.api.navigate(plan.navigate[0], plan.navigate[1]);
        return;
      }
      if (plan.dialog === 'link-from') {
        dialog.value = null;
        linkingFrom.value = { id: selection.id, row: selection.data };
        return;
      }
      if (plan.dialog === 'move') {
        linkingFrom.value = null;
        dialog.value = { kind: 'move', row: selection.data };
        return;
      }
      if (plan.dialog === 'link') {
        linkingFrom.value = null;
        dialog.value = { kind: 'link', a: plan.a, b: plan.b, label: plan.label, instead: plan.instead };
        return;
      }
      if (plan.confirm && !window.confirm(plan.confirm)) return;
      try {
        await one(props.api, plan.call, plan.args);
        props.api.toast('success', plan.done);
        changed();
      } catch (err) {
        props.api.toast('error', errorText(err));
      }
    }

    function editor() {
      if (linkingFrom.value) {
        return h('p', { class: 'mem-note-box mem-linking', role: 'status' }, [
          `Click the memory to link "${linkingFrom.value.row.slug}" to. `,
          h('button', { class: 'btn small', type: 'button', onClick: () => { linkingFrom.value = null; } }, 'Cancel'),
        ]);
      }
      const d = dialog.value;
      if (!d) return null;
      const close = () => { dialog.value = null; };
      if (d.kind === 'move') {
        return h(MoveDialog, { key: `move/${d.row.scope}/${d.row.slug}`, api: props.api, row: d.row, onDone: close, onCancel: close });
      }
      return h(LinkDialog, {
        key: `link/${d.a.slug}/${d.b.slug}/${d.instead}`, api: props.api, a: d.a, b: d.b, label: d.label, instead: d.instead, onDone: close, onCancel: close,
      });
    }

    onMounted(load);
    watch(() => [state.selection, state.version], load);

    return () => h('div', { class: 'mem-tab mem-graph-tab' }, [
      h(Header, { api: props.api, note: 'Memories and the decisions between them' }),
      error.value ? h('p', { class: 'mem-error', role: 'alert' }, error.value) : null,
      h('p', { class: 'muted mem-graph-help' }, [
        busy.value ? 'Loading… ' : `${gm.graphSummary(graph.value)}. `,
        'The more memories one is linked to, the bigger it is drawn. Click a memory to read it in full beside the graph; double click (or Expand) adds its sessions and facts. To link two memories: "Link to…" on the first one\'s card, then click the other; a selected link can be changed, turned around or removed.',
      ]),
      editor(),
      props.api.graph(graph.value, {
        onExpand: expand,
        onSelect: showFull,
        styleOf: sizeOf,
        card: { actions: gm.cardActions, onAction, expand: gm.expandText },
        height: '64vh',
        emptyText: busy.value ? 'Loading…' : (state.selection === model.GLOBAL ? 'No global memory yet.' : 'No memory yet.'),
      }),
    ]);
  },
};
