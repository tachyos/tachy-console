// In-memory handoff only. Revalidate the complete next generation before download.
let pending;
export function openDraft(plan) {
  pending=structuredClone(plan);
  location.hash='config';
}
export function takeDraft() {
  const plan=pending;
  pending=undefined;
  return plan;
}
