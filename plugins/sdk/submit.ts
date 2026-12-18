// An allow-scripts frame can block native form submission before Vue receives
// the submit event. Keep native constraint validation and the form's existing
// @submit.prevent handler, without allowing form navigation in the sandbox.
export function submitInSandbox(event: MouseEvent) {
  if (window === window.parent || event.defaultPrevented) return
  const button = event.currentTarget as HTMLButtonElement
  const form = button.form
  if (!form) return
  event.preventDefault()
  if (form.reportValidity()) {
    form.dispatchEvent(new SubmitEvent('submit', { bubbles: true, cancelable: true, submitter: button }))
  }
}
