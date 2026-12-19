<script lang="ts">
  import type { GroupRef, Visibility } from './api';
  import { groupLabel, t } from './i18n';

  let {
    visibility = $bindable(),
    selected = $bindable(),
    groups,
  }: { visibility: Visibility; selected: number[]; groups: GroupRef[] } = $props();

  const id = $props.id();
  const options: { value: Visibility; label: string; hint: string }[] = [
    { value: 'everyone', label: t.visEveryone, hint: t.visEveryoneHint },
    { value: 'public', label: t.visPublic, hint: t.visPublicHint },
    { value: 'groups', label: t.visGroups, hint: t.visGroupsHint },
  ];

  function toggle(groupId: number, checked: boolean) {
    selected = checked ? [...selected, groupId] : selected.filter((g) => g !== groupId);
  }
</script>

<fieldset>
  <legend>{t.visibleTo}</legend>
  {#each options as option (option.value)}
    <label class="option">
      <input type="radio" name="{id}-visibility" value={option.value} bind:group={visibility} />
      <span><strong>{option.label}</strong><small>{option.hint}</small></span>
    </label>
  {/each}
  {#if visibility === 'groups'}
    <div class="groups">
      {#each groups as group (group.id)}
        <label class="check">
          <input
            type="checkbox"
            checked={selected.includes(group.id)}
            onchange={(e) => toggle(group.id, e.currentTarget.checked)}
          />
          {groupLabel(group)}
        </label>
      {:else}
        <p class="hint">{t.noGroupsYet}</p>
      {/each}
    </div>
  {/if}
</fieldset>

<style>
  fieldset {
    border: 0;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 6px;
  }
  legend {
    font-weight: 600;
    font-size: 0.9rem;
    margin-bottom: 6px;
  }
  .option {
    display: flex;
    gap: 10px;
    align-items: flex-start;
    cursor: pointer;
  }
  .option input {
    margin-top: 4px;
  }
  .option span {
    display: grid;
  }
  small,
  .hint {
    color: var(--muted);
    font-size: 0.82rem;
  }
  .groups {
    display: flex;
    flex-wrap: wrap;
    gap: 6px 14px;
    padding-left: 26px;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 6px;
  }
</style>
