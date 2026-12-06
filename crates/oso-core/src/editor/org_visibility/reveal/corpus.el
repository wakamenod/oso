;;; corpus.el --- Org's check before an edit at a fold, for oso's tests -*- lexical-binding: t -*-

;; Prints `corpus.txt': for each of a fixed list and a seeded random set of synthetic Org
;; documents, in several fold states, what Org's `org-fold-check-before-invisible-edit' does
;; with `org-fold-catch-invisible-edits' at its default, `smart', at every place where the
;; character at point or the one before it is hidden, for the kinds `insert', `delete' and
;; `delete-backward': whether the edit goes on (`+') or is refused (`!'), and what hides after
;; the check, before any edit. Offsets are 0-based bytes (the documents are ASCII). Run it in a
;; scratch directory, with no init file and a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `doc TEXT' (line breaks written `\n'); `state NAME RUNS', the hidden runs as
;; `START-END', `-' for none; then `AT R RUNS|R RUNS|R RUNS' for the three kinds in that order.

(require 'org)

(defun cx-runs ()
  (let ((pos (point-min)) (out nil))
    (while (< pos (point-max))
      (let ((next (next-single-char-property-change pos 'invisible)))
        (when (get-char-property pos 'invisible)
          ;; Runs of different folds that touch are one run of hidden text.
          (if (and out (= (cdar out) (1- pos)))
              (setcdr (car out) (1- next))
            (push (cons (1- pos) (1- next)) out)))
        (setq pos next)))
    (if out
        (mapconcat (lambda (run) (format "%d-%d" (car run) (cdr run))) (nreverse out) " ")
      "-")))

(defun cx-random-doc ()
  (let ((parts nil) (n (+ 2 (random 6))))
    (when (zerop (random 3)) (push "intro\n" parts))
    (dotimes (_ n)
      (push (concat (make-string (1+ (random 3)) ?*) " H" (number-to-string (random 100)) "\n")
            parts)
      (dotimes (_ (random 3))
        (push (pcase (random 5)
                (0 ":LOG:\nl\n:END:\n")
                (1 "#+begin_src sh\necho\n#+end_src\n")
                (2 "\n")
                (_ "text\n"))
              parts)))
    (let ((text (apply #'concat (nreverse parts))))
      (if (zerop (random 4)) (substring text 0 -1) text))))

(defun cx-overview ()
  "`S-TAB' once, then every drawer folded."
  (goto-char (point-min))
  (let ((last-command nil) (this-command 'org-shifttab)) (org-shifttab))
  (org-cycle-hide-drawers 'all))

(defun cx-state (name)
  (org-fold-show-all)
  (pcase name
    ("open" (let ((org-startup-folded 'content)) (org-cycle-set-startup-visibility)))
    ("overview" (cx-overview))
    (_ (let ((heading (string-to-number name)))
         (cx-overview)
         (goto-char (1+ heading))
         (let ((last-command 'other) (this-command 'org-cycle)) (org-cycle))))))

(defun cx-places ()
  (let (places)
    (save-excursion
      (goto-char (point-min))
      (while (not (eobp))
        (let ((bol (point)) (eol (line-end-position)))
          (dolist (at (list bol (+ bol (/ (- eol bol) 2)) eol))
            (unless (memq at places) (push at places))))
        (forward-line 1)))
    (unless (memq (point-max) places) (push (point-max) places))
    (sort places #'<)))

(random "oso-org-edits")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(set-buffer (get-buffer-create "edits.org"))
(switch-to-buffer (current-buffer))
(dolist (text (append '("* A\nbody a\n** A1\nx1\n:LOG:\nl\n:END:\n** A2\nx2\n*** A21\ny\n* B\nb\n"
                        "intro\n:PROPERTIES:\n:K: v\n:END:\n* A\n** A1\n\n\n** A2\n")
                      (let (docs) (dotimes (_ 12) (push (cx-random-doc) docs)) docs)))
  (erase-buffer) (insert text)
  (let ((org-startup-folded 'showall)) (org-mode))
  (princ (format "doc %s\n" (replace-regexp-in-string "\n" "\\\\n" text)))
  ;; `TAB' on a heading the overview shows.
  (let ((headings nil))
    (cx-overview)
    (goto-char (point-min))
    (while (re-search-forward "^\\*+ " nil t)
      (unless (invisible-p (line-beginning-position))
        (push (1- (line-beginning-position)) headings)))
    (dolist (state (append '("open" "overview")
                           (when headings
                             (list (number-to-string (nth (random (length headings)) headings))))))
      (cx-state state)
      (princ (format "state %s %s\n" state (cx-runs)))
      (let ((places nil))
        (dotimes (i (1+ (buffer-size)))
          (let ((at (1+ i)))
            (when (or (and (< at (point-max)) (get-char-property at 'invisible))
                      (and (> at (point-min)) (get-char-property (1- at) 'invisible)))
              (push at places))))
        (dolist (at (nreverse places))
          (princ (format "%d" (1- at)))
          (let ((sep " "))
            (dolist (kind '(insert delete delete-backward))
              (cx-state state)
              (goto-char at)
              (let ((refused (condition-case nil
                                 (progn (org-fold-check-before-invisible-edit kind) nil)
                               (user-error t))))
                (princ (format "%s%s %s" sep (if refused "!" "+") (cx-runs))))
              (setq sep "|")))
          (princ "\n"))))))

;;; corpus.el ends here
