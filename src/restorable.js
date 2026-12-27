// No field contents or messages leave the page. Only the eligibility flag is queried.
(() => {
  let edited = false
  const mark = event => { if (event.isTrusted) edited = true }
  for (const type of ['input', 'change', 'submit', 'compositionstart', 'drop']) {
    addEventListener(type, mark, true)
  }
  addEventListener('keydown', event => {
    // Scrolling and tabbing are not edits. Be conservative with custom editors.
    if (!event.ctrlKey && !event.metaKey &&
        (event.key.length === 1 && event.key !== ' ' ||
         ['Backspace', 'Delete', 'Enter'].includes(event.key) ||
         event.target.closest?.('canvas,[contenteditable=true],[role=textbox]'))) mark(event)
  }, true)
  addEventListener('pointerdown', event => {
    if (event.target.closest?.('canvas,iframe,[contenteditable=true]')) mark(event)
  }, true)
  // Edits inside a frame are invisible here, so a frame that had focus always counts.
  addEventListener('blur', () => {
    if (document.activeElement?.tagName === 'IFRAME') edited = true
  })
  Object.defineProperty(window, '__livyRestorable', {
    get: () => !edited && !window.opener && document.readyState !== 'loading' &&
      document.activeElement?.tagName !== 'IFRAME' &&
      !document.querySelector('input[type=password],textarea:focus,[contenteditable=true]:focus,iframe:focus') &&
      !document.pictureInPictureElement &&
      ![...document.querySelectorAll('audio,video')].some(x => !x.paused && !x.ended &&
        // Silent autoplay is decoration or advertising, not something being watched.
        !(x.tagName === 'VIDEO' && (x.muted || !x.volume) && (x.autoplay || !x.controls)))
  })
})()
