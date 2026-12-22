// Backoffice behaviour. Every page works without this file: forms post and
// links navigate. The script adds confirmation, live regeneration progress,
// bulk selection and keyboard shortcuts.
(function () {
  'use strict';

  const $ = (selector, root) => (root || document).querySelector(selector);
  const $$ = (selector, root) => Array.from((root || document).querySelectorAll(selector));

  // ---------- one-time messages ----------
  // A reload must not show "saved" or "deleted" again.
  const url = new URL(window.location.href);
  if (['saved', 'deleted', 'queued'].some((name) => url.searchParams.has(name))) {
    ['saved', 'deleted', 'queued'].forEach((name) => url.searchParams.delete(name));
    window.history.replaceState({}, '', url.pathname + url.search + url.hash);
  }

  // ---------- confirm dialog ----------
  const dialog = $('#confirm-dialog');
  const confirmOk = $('#confirm-ok');
  const confirmCancel = $('#confirm-cancel');

  // Resolves to true when the operator confirms. Without `action` the dialog
  // only informs: it has one button.
  function ask(options) {
    $('#confirm-title').textContent = options.title;
    $('#confirm-body').textContent = options.body;
    confirmOk.hidden = !options.action;
    confirmOk.textContent = options.action || '';
    confirmOk.className = options.danger ? 'btn btn-danger-solid' : 'btn btn-primary';
    confirmCancel.textContent = options.action ? 'Cancel' : 'OK';

    return new Promise(function (resolve) {
      function onOk() {
        dialog.close('ok');
      }
      function onCancel() {
        dialog.close('cancel');
      }
      function onClose() {
        confirmOk.removeEventListener('click', onOk);
        confirmCancel.removeEventListener('click', onCancel);
        dialog.removeEventListener('close', onClose);
        resolve(dialog.returnValue === 'ok');
      }
      confirmOk.addEventListener('click', onOk);
      confirmCancel.addEventListener('click', onCancel);
      dialog.addEventListener('close', onClose);
      dialog.returnValue = 'cancel';
      dialog.showModal();
    });
  }

  // ---------- unsaved edits ----------
  const editForm = $('#edit-form');
  let dirty = !!editForm && editForm.hasAttribute('data-unsaved');
  let leaving = false;

  function warnBeforeLeave(event) {
    if (dirty && !leaving) {
      event.preventDefault();
    }
  }

  if (editForm) {
    if (dirty) {
      window.addEventListener('beforeunload', warnBeforeLeave);
    }
    editForm.addEventListener('input', function () {
      if (!dirty) {
        dirty = true;
        window.addEventListener('beforeunload', warnBeforeLeave);
      }
    });
    editForm.addEventListener('submit', function () {
      leaving = true;
    });
    editForm.addEventListener('keydown', function (event) {
      if (event.key === 'Enter' && (event.ctrlKey || event.metaKey)) {
        event.preventDefault();
        editForm.requestSubmit();
      }
    });
  }

  // ---------- regeneration ----------
  const regen = initRegen($('[data-regen]'));

  function initRegen(root) {
    if (!root) {
      return null;
    }

    const job = $('#job');
    const title = $('#job-title');
    const message = $('#job-message');
    const alert = $('#job-alert');
    const hint = $('#job-hint');
    const elapsed = $('#job-elapsed');
    const buttons = $$('.regen-form button[type="submit"]');
    const hintText = hint.textContent;
    const version = root.dataset.version;
    const socket = window.io ? window.io() : null;
    let state = job.dataset.state;
    let startedAt = 0;
    let clock = 0;
    let poll = 0;

    function setState(next) {
      state = next;
      job.dataset.state = next;
      buttons.forEach(function (button) {
        if (next === 'running') {
          button.setAttribute('aria-disabled', 'true');
        } else {
          button.removeAttribute('aria-disabled');
        }
      });
    }

    function tick() {
      const seconds = Math.floor((Date.now() - startedAt) / 1000);
      elapsed.textContent = Math.floor(seconds / 60) + ':' + String(seconds % 60).padStart(2, '0');
    }

    function watch() {
      window.clearInterval(poll);
      poll = window.setInterval(checkStatus, 10000);
    }

    function run(text) {
      title.textContent = 'Regeneration in progress';
      message.textContent = text;
      alert.textContent = '';
      hint.textContent = hintText;
      if (state !== 'running') {
        setState('running');
        startedAt = Date.now();
        tick();
        clock = window.setInterval(tick, 1000);
        watch();
      }
    }

    function finish(ok, text) {
      window.clearInterval(clock);
      window.clearInterval(poll);
      setState(ok ? 'done' : 'failed');
      title.textContent = ok ? 'Regeneration complete' : 'Regeneration failed';
      message.textContent = ok ? text : '';
      alert.textContent = ok ? '' : text;
    }

    // Shows the new image, title and prompt. A reload would discard unsaved
    // edits, so then the operator decides when to reload.
    function showResult(redirectTo) {
      if (dirty) {
        message.textContent += ' Reload the page to see the result. Your unsaved edits will be lost.';
        return;
      }
      window.setTimeout(function () {
        leaving = true;
        window.location.href = redirectTo || window.location.pathname + window.location.search;
      }, 900);
    }

    // The server is the source of truth when an event was missed: the phone
    // was locked, the socket dropped, or the socket.io script did not load.
    function checkStatus() {
      if (state !== 'running') {
        return;
      }
      fetch(root.dataset.statusUrl, { headers: { 'X-Requested-With': 'XMLHttpRequest' } })
        .then(function (response) {
          return response.ok ? response.json() : null;
        })
        .then(function (status) {
          if (!status || status.running || state !== 'running') {
            return;
          }
          if (status.version === version) {
            finish(false, 'The regeneration stopped and nothing changed. It probably failed. Start it again.');
          } else {
            finish(true, 'The regeneration is complete.');
            showResult();
          }
        })
        .catch(function () {});
    }

    function start(form) {
      run('Starting.');
      job.scrollIntoView({ block: 'nearest' });

      fetch(form.action, {
        method: 'POST',
        headers: { 'X-Requested-With': 'XMLHttpRequest' },
        body: new URLSearchParams(new FormData(form)),
      })
        .then(function (response) {
          return response
            .json()
            .catch(function () {
              return {};
            })
            .then(function (data) {
              if (response.status === 202) {
                message.textContent = 'Started. Waiting for the first update.';
              } else {
                finish(false, data.message || 'The regeneration did not start. Try again.');
              }
            });
        })
        .catch(function () {
          finish(false, 'The regeneration did not start. Check the connection, then try again.');
        });
    }

    if (socket) {
      // A reconnect gives a new socket id, which is in no room: subscribe on
      // each connect, not only on the first.
      socket.on('connect', function () {
        socket.emit(root.dataset.regenSubscribe, root.dataset.regenUuid);
        if (state === 'running') {
          hint.textContent = hintText;
          checkStatus();
        }
      });
      socket.on('disconnect', function () {
        if (state === 'running') {
          hint.textContent = 'The live connection dropped. The job continues on the server. This page checks again every 10 seconds.';
        }
      });
      socket.on(root.dataset.regenEvent, function (update) {
        if (update.failed) {
          finish(false, update.message);
        } else if (update.done) {
          finish(true, update.message);
          showResult(update.redirectTo);
        } else {
          run(update.message);
        }
      });
      // An open socket keeps the page out of the back/forward cache.
      window.addEventListener('pagehide', function () {
        socket.disconnect();
      });
      window.addEventListener('pageshow', function (event) {
        if (event.persisted) {
          socket.connect();
        }
      });
    }

    document.addEventListener('visibilitychange', function () {
      if (document.visibilityState === 'visible') {
        checkStatus();
      }
    });

    if (state === 'running') {
      watch();
    }

    return {
      start: start,
      isRunning: function () {
        return state === 'running';
      },
    };
  }

  // ---------- confirmed forms ----------
  document.addEventListener('submit', function (event) {
    const form = event.target;
    if (!form.dataset.confirmTitle) {
      return;
    }
    event.preventDefault();

    const isRegen = form.classList.contains('regen-form');
    if (isRegen && regen.isRunning()) {
      return;
    }
    if (isRegen && dirty) {
      ask({
        title: 'Save your changes first',
        body: 'A regeneration uses the saved title and prompt, then reloads this page. Your unsaved edits would be lost.',
      });
      return;
    }

    ask({
      title: form.dataset.confirmTitle,
      body: form.dataset.confirmBody,
      action: form.dataset.confirmAction,
      danger: form.hasAttribute('data-confirm-danger'),
    }).then(function (confirmed) {
      if (!confirmed) {
        return;
      }
      if (isRegen) {
        regen.start(form);
      } else {
        leaving = true;
        form.submit();
      }
    });
  });

  // ---------- bulk selection ----------
  const bulkForm = $('#bulk-form');
  if (bulkForm) {
    const boxes = $$('input[name="ids"]', bulkForm);
    const bar = $('.bulk-bar', bulkForm);
    const count = $('#bulk-count');
    let lastIndex = -1;

    const sync = function () {
      const selected = boxes.filter(function (box) {
        return box.checked;
      }).length;
      const noun = selected === 1 ? 'art' : 'arts';
      bar.dataset.count = selected;
      count.textContent = selected + ' ' + noun + ' selected';
      bulkForm.dataset.confirmTitle = 'Delete ' + selected + ' ' + noun + '?';
    };

    const setAll = function (checked) {
      boxes.forEach(function (box) {
        box.checked = checked;
      });
      sync();
    };

    boxes.forEach(function (box, index) {
      // Shift-click selects the range from the last clicked box.
      box.addEventListener('click', function (event) {
        if (event.shiftKey && lastIndex >= 0) {
          const from = Math.min(lastIndex, index);
          const to = Math.max(lastIndex, index);
          for (let i = from; i <= to; i += 1) {
            boxes[i].checked = box.checked;
          }
        }
        lastIndex = index;
        sync();
      });
    });
    $('#bulk-all').addEventListener('click', function () {
      setAll(true);
    });
    $('#bulk-none').addEventListener('click', function () {
      setAll(false);
    });
    // The browser restores checked boxes on Back.
    window.addEventListener('pageshow', sync);
  }

  // ---------- keyboard shortcuts ----------
  // WCAG 2.1.4: single-key shortcuts need a way to turn them off.
  const shortcutsDialog = $('#shortcuts-dialog');
  const shortcutsToggle = $('#shortcuts-toggle');
  const shortcutsOn = function () {
    return window.localStorage.getItem('backoffice-shortcuts') !== 'off';
  };

  if (shortcutsDialog) {
    shortcutsToggle.checked = shortcutsOn();
    shortcutsToggle.addEventListener('change', function () {
      window.localStorage.setItem('backoffice-shortcuts', shortcutsToggle.checked ? 'on' : 'off');
    });
    $('#shortcuts-open').addEventListener('click', function () {
      shortcutsDialog.showModal();
    });

    const follow = function (selector) {
      const link = $(selector);
      if (link) {
        link.click();
      }
    };
    const submit = function (selector) {
      const form = $(selector);
      if (form) {
        form.requestSubmit();
      }
    };

    document.addEventListener('keydown', function (event) {
      if (event.ctrlKey || event.metaKey || event.altKey || !shortcutsOn() || $('dialog[open]')) {
        return;
      }
      if (event.target.closest('input, textarea, select, [contenteditable]')) {
        return;
      }

      switch (event.key) {
        case '/': {
          const search = $('#search');
          if (search) {
            search.focus();
            search.select();
          } else {
            window.location.href = '/backoffice/arts';
          }
          break;
        }
        case 'j':
        case 'ArrowRight':
          follow('a[rel="next"]');
          break;
        case 'k':
        case 'ArrowLeft':
          follow('a[rel="prev"]');
          break;
        case 'e': {
          const field = $('#title');
          if (field) {
            field.focus();
          }
          break;
        }
        case 'r':
          submit('#rerender-form');
          break;
        case 'd':
          submit('#delete-form');
          break;
        case '?':
          shortcutsDialog.showModal();
          break;
        default:
          return;
      }
      event.preventDefault();
    });
  }
})();
