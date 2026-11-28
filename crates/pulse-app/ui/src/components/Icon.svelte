<script lang="ts" module>
  // Line icons from the prototype (16×16, stroked with the current colour).
  export const ICONS: Record<string, string> = {
    overview: '<rect x="2.5" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="9" y="2.5" width="4.5" height="4.5" rx="1"/><rect x="2.5" y="9" width="4.5" height="4.5" rx="1"/><rect x="9" y="9" width="4.5" height="4.5" rx="1"/>',
    processes: '<path d="M2.5 4h11M2.5 8h11M2.5 12h7"/>',
    cpu: '<rect x="4" y="4" width="8" height="8" rx="1.5"/><path d="M6.5 1.5v2M9.5 1.5v2M6.5 12.5v2M9.5 12.5v2M1.5 6.5h2M1.5 9.5h2M12.5 6.5h2M12.5 9.5h2"/>',
    memory: '<rect x="1.5" y="4.5" width="13" height="6" rx="1"/><path d="M4 10.5v2M7 10.5v2M10 10.5v2M13 10.5v2M4.5 7.5h2M8.5 7.5h3"/>',
    gpu: '<rect x="1.5" y="4" width="13" height="7.5" rx="1.5"/><circle cx="5.5" cy="7.75" r="1.6"/><circle cx="10.5" cy="7.75" r="1.6"/>',
    storage: '<ellipse cx="8" cy="4" rx="5.5" ry="2"/><path d="M2.5 4v8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2V4M2.5 8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2"/>',
    network: '<path d="M4.5 2v10M2 9.5 4.5 12 7 9.5M11.5 14V4M9 6.5 11.5 4 14 6.5"/>',
    ports: '<circle cx="8" cy="8" r="5.5"/><path d="M2.5 8h11M8 2.5c2 2 2 9 0 11M8 2.5c-2 2-2 9 0 11"/>',
    projects: '<path d="M2 4.5c0-.6.4-1 1-1h3l1.5 1.5H13c.6 0 1 .4 1 1v6c0 .6-.4 1-1 1H3c-.6 0-1-.4-1-1z"/>',
    containers: '<path d="M8 1.8 13.5 5v6L8 14.2 2.5 11V5zM2.5 5 8 8.2 13.5 5M8 8.2v6"/>',
    agents: '<rect x="3" y="5" width="10" height="8" rx="2"/><path d="M8 5V2.5M6 9h.01M10 9h.01"/>',
    devices: '<path d="M3 9V8a5 5 0 0 1 10 0v1"/><rect x="2" y="9" width="3" height="4.5" rx="1"/><rect x="11" y="9" width="3" height="4.5" rx="1"/>',
    history: '<circle cx="8" cy="8" r="5.5"/><path d="M8 5v3.2l2 1.3"/>',
    settings: '<circle cx="8" cy="8" r="2"/><path d="M8 1.8v2M8 12.2v2M1.8 8h2M12.2 8h2M3.6 3.6 5 5M11 11l1.4 1.4M3.6 12.4 5 11M11 5l1.4-1.4"/>',
    about: '<circle cx="8" cy="8" r="5.5"/><path d="M8 7.2v3.8M8 5h.01"/>',
    battery: '<rect x="1.5" y="5" width="11.5" height="6" rx="1.2"/><path d="M14.5 7v2M3.5 7v2"/>',
    x: '<path d="m4 4 8 8M12 4l-8 8"/>',
    search: '<circle cx="7" cy="7" r="4.5"/><path d="m10.5 10.5 3 3"/>',
    menu: '<path d="M2.5 4.5h11M2.5 8h11M2.5 11.5h11"/>',
    copy: '<rect x="5.5" y="5.5" width="8" height="8" rx="1.5"/><path d="M10.5 5.5v-2a1 1 0 0 0-1-1h-6a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2"/>',
    warn: '<path d="M8 2 14.5 13.5h-13zM8 6.5v3.2M8 11.6h.01"/>',
    check: '<path d="m3 8.5 3.2 3.2L13 4.8"/>',
    shield: '<path d="M8 1.8 13 3.6v4.2c0 3-2.1 5.3-5 6.4-2.9-1.1-5-3.4-5-6.4V3.6z"/>',
    folder: '<path d="M2 4.5c0-.6.4-1 1-1h3l1.5 1.5H13c.6 0 1 .4 1 1v6c0 .6-.4 1-1 1H3c-.6 0-1-.4-1-1z"/>',
    pulse: '<path d="M1.5 8.5h2.7l2-5.3 3.3 10 2-4.7h3"/>',
  };
</script>

<script lang="ts">
  let { name }: { name: string } = $props();
</script>

<svg class="ic" viewBox="0 0 16 16" aria-hidden="true" focusable="false">{@html ICONS[name] ?? ''}</svg>
