;;; record.el --- run oso's Emacs probes and print what Emacs did -*- lexical-binding: t -*-

;; Reads the probes file named on the command line (`probes.txt' beside this file says its
;; format) and prints, as JSON, what Emacs does with each probe's keys on its text (ADR 0273).
;; Run it through `just emacs-probes', which runs, in a scratch home,
;;
;;   emacs -Q --batch -l record.el probes.txt > recorded.json
;;
;; Each probe runs in a fresh buffer, with `transient-mark-mode' on as an interactive Emacs
;; has it, the mode its file name gives, and no kill ring, mark ring or search ring left by
;; the probe before. The keys run as a keyboard macro, so an error stops them, as it stops a
;; macro, and is recorded. Positions are 0-based character offsets.
;;
;; Written for oso; nothing here comes from Emacs's own tests.

(require 'org)
(require 'subr-x)
(require 'cl-lib)

(defun probes-read (file)
  "The probes of FILE, as alists, in order."
  (let (probes probe lines)
    (cl-flet ((finish ()
                (when probe
                  (push (cons (cons 'lines (nreverse lines)) probe) probes)
                  (setq probe nil lines nil))))
      (dolist (line (split-string (with-temp-buffer
                                    (insert-file-contents file)
                                    (buffer-string))
                                  "\n"))
        (cond
         ((string-prefix-p ";" line))
         ((string-empty-p line))
         ((string-prefix-p "probe " line)
          (finish)
          (setq probe (list (cons 'name (substring line 6)))))
         ((not probe) (error "A line outside a probe: %s" line))
         ((string= line "|") (push "" lines))
         ((string-prefix-p "| " line) (push (substring line 2) lines))
         ((string-match "\\`\\(adr\\|file\\|keys\\) \\(.+\\)\\'" line)
          (push (cons (intern (match-string 1 line)) (match-string 2 line)) probe))
         (t (error "Not a probe's line: %s" line))))
      (finish))
    (nreverse probes)))

(defun probes-marked (text marker)
  "TEXT without MARKER, and where MARKER was, or nil."
  (let ((at (string-search marker text)))
    (if at
        (progn
          (when (string-search marker text (1+ at))
            (error "%s twice in %S" marker text))
          (cons (concat (substring text 0 at) (substring text (+ at (length marker)))) at))
      (cons text nil))))

(defun probes-input (probe)
  "PROBE's file, keys, text, point and mark."
  (let* ((marked (string-join (alist-get 'lines probe) "\n"))
         ;; Point first: the mark's offset is then in the text without either marker.
         (point (probes-marked marked "-!-"))
         (mark (probes-marked (car point) "-m-"))
         (point-at (cdr point))
         (mark-at (cdr mark)))
    (unless point-at
      (error "No point in probe %s" (alist-get 'name probe)))
    (when (and mark-at (< mark-at point-at))
      (setq point-at (- point-at (length "-m-"))))
    (list (or (alist-get 'file probe) "probe")
          (or (alist-get 'keys probe) (error "No keys in probe %s" (alist-get 'name probe)))
          (car mark)
          point-at
          mark-at)))

(defun probes-run (probe)
  "What Emacs does with PROBE, as an alist for `json-serialize'."
  (pcase-let ((`(,file ,keys ,text ,point ,mark) (probes-input probe))
              (buffer (generate-new-buffer "probe")))
    (setq kill-ring nil kill-ring-yank-pointer nil global-mark-ring nil
          search-ring nil regexp-search-ring nil last-command nil)
    (switch-to-buffer buffer)
    (insert text)
    (let ((buffer-file-name (expand-file-name file temporary-file-directory)))
      (set-auto-mode))
    (transient-mark-mode 1)
    (setq mark-ring nil buffer-undo-list nil)
    (set-marker (mark-marker) (and mark (1+ mark)))
    (deactivate-mark)
    (goto-char (1+ point))
    (let ((error-text :null))
      (condition-case failure
          (execute-kbd-macro (kbd keys))
        ((error quit) (setq error-text (error-message-string failure))))
      (prog1
          `((name . ,(alist-get 'name probe))
            (file . ,file)
            (keys . ,keys)
            (text . ,text)
            (point . ,point)
            (mark . ,(or mark :null))
            (mode . ,(symbol-name major-mode))
            (result . ((point . ,(1- (point)))
                       (mark . ,(if (mark t) (1- (mark t)) :null))
                       (active . ,(if (region-active-p) t :false))
                       (text . ,(buffer-substring-no-properties (point-min) (point-max)))
                       (error . ,error-text))))
        (set-buffer-modified-p nil)
        (kill-buffer buffer)))))

(let ((probes (probes-read (or (car command-line-args-left)
                               (error "Name the probes file"))))
      (first t))
  (setq command-line-args-left nil)
  (princ (format "{\"emacs\": %s, \"org\": %s, \"probes\": [\n"
                 (json-serialize emacs-version) (json-serialize (org-version))))
  (dolist (probe probes)
    (unless first (princ ",\n"))
    (setq first nil)
    (princ (json-serialize (probes-run probe))))
  (princ "\n]}\n"))

;;; record.el ends here
