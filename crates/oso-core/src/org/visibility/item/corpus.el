;;; corpus.el --- What TAB on a plain list item folds, for oso's tests -*- lexical-binding: t -*-

;; Prints `corpus.txt': for each of a fixed list and a seeded random set of synthetic Org
;; documents with lists, in three fold states, what Org hides after `TAB', `TAB TAB' and
;; `TAB TAB TAB' on each item's line that shows, each run as one keyboard macro so that Org's
;; `last-command' check sees the earlier ones, and after one `TAB' in the middle of the line.
;; `org-cycle-level-after-item/entry-creation' is off: TAB on an empty item re-indents it in
;; Org, which oso does not yet do. Offsets are 0-based bytes (the documents are ASCII). Run it
;; in a scratch directory, with no init file and a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `doc TEXT' (line breaks written `\n', tabs `\t'); `state NAME RUNS', where NAME is
;; `all', `open' (as Org opens the file) or `child:N' (all shown, then `TAB' on the item at N),
;; and RUNS the hidden runs as `START-END', `-' for none; then `AT M1 R1|M2 R2|M3 R3|MM RM',
;; each message (spaces written `_') and the runs after one, two and three `TAB's at the
;; item's line start and one at its middle.

(require 'org)

(defvar ic-said nil)
(advice-add 'message :around
            (lambda (f fmt &rest args)
              (when fmt (setq ic-said (apply #'format-message fmt args)))
              (apply f fmt args)))

(defun ic-runs ()
  (let ((pos (point-min)) (out nil))
    (while (< pos (point-max))
      (let ((next (next-single-char-property-change pos 'invisible)))
        (when (get-char-property pos 'invisible)
          (if (and out (= (cdar out) (1- pos)))
              (setcdr (car out) (1- next))
            (push (cons (1- pos) (1- next)) out)))
        (setq pos next)))
    (if out
        (mapconcat (lambda (run) (format "%d-%d" (car run) (cdr run))) (nreverse out) " ")
      "-")))

(defun ic-pick (list) (nth (random (length list)) list))

(defun ic-line ()
  "One random line of a document with lists and headings."
  (let ((indent (make-string (ic-pick '(0 0 0 2 2 3 4 6)) ?\s)))
    (pcase (random 18)
      ((or 0 1 2 3 4 5 6) (concat indent (ic-pick '("- " "+ " "1. " "2) " "* ")) "item"))
      ((or 7 8) (concat indent "  body"))
      ((or 9 10) "")
      (11 (concat (make-string (1+ (random 2)) ?*) " H"))
      (12 "text at the margin")
      (13 (concat indent (ic-pick '("-" "- " "1."))))
      (14 (concat indent "  #+begin_src sh\n" indent "  - in src\n" indent "  #+end_src"))
      (15 (concat indent "  :LOG:\n" indent "  - in drawer\n" indent "  :END:"))
      (16 (concat indent "- item\n" indent "  - child\n" indent "    body\n" indent "  - child"))
      (_ "* H :ARCHIVE:\n  - archived item"))))

(defun ic-doc ()
  (let (lines)
    (dotimes (_ (+ 3 (random 10))) (push (ic-line) lines))
    (concat (mapconcat #'identity (nreverse lines) "\n") (if (zerop (random 4)) "" "\n"))))

(defun ic-state (name)
  (org-fold-show-all)
  (cond
   ((equal name "open") (let ((org-startup-folded 'content)) (org-cycle-set-startup-visibility)))
   ((string-prefix-p "child:" name)
    (goto-char (1+ (string-to-number (substring name 6))))
    (ic-keys "TAB"))))

(defun ic-keys (keys)
  (setq ic-said nil last-command nil)
  (let ((org-cycle-level-after-item/entry-creation nil))
    (condition-case nil (execute-kbd-macro (kbd keys)) (error nil))))

(defun ic-items ()
  "The starts of the lines Org reads as items, in order."
  (let (items)
    (save-excursion
      (goto-char (point-min))
      (while (not (eobp))
        (when (org-at-item-p) (push (point) items))
        (forward-line 1)))
    (nreverse items)))

(defun ic-case (state at keys)
  (ic-state state)
  (goto-char at)
  (ic-keys keys)
  (format "%s %s" (replace-regexp-in-string " " "_" (or ic-said "")) (ic-runs)))

(random "oso-org-item-cycle")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(set-buffer (get-buffer-create "items.org"))
(switch-to-buffer (current-buffer))
(dolist (text (append '("* H\n- a\n  body a\n  - a1\n    x\n  - a2\n- b\n  - b1\n\n- c\nafter\n"
                        "- top\n  1. one\n     more\n  2) two\n\n\n- next\ntext\n"
                        "* H\n  + i\n    + j\n  + k\n\n\n* G\n- g\n  body\n")
                      (let (docs) (dotimes (_ 60) (push (ic-doc) docs)) (nreverse docs))))
  (erase-buffer) (insert text)
  (let ((org-startup-folded 'showeverything)) (org-mode))
  (princ (format "doc %s\n" (replace-regexp-in-string
                             "\t" "\\\\t" (replace-regexp-in-string "\n" "\\\\n" text))))
  (let* ((items (ic-items))
         (child (seq-find (lambda (at)
                            (save-excursion
                              (goto-char at)
                              (let ((struct (org-list-struct)))
                                (and (org-list-has-child-p at struct)
                                     (> (org-list-get-item-end-before-blank at struct)
                                        (line-end-position))))))
                          (reverse items)))
         (states (append '("all" "open") (when child (list (format "child:%d" (1- child)))))))
    (dolist (state states)
      (ic-state state)
      (princ (format "state %s %s\n" state (ic-runs)))
      (dolist (at items)
        (ic-state state)
        (unless (invisible-p at)
          (let ((middle (+ at (/ (- (save-excursion (goto-char at) (line-end-position)) at) 2))))
            (princ (format "%d %s|%s|%s|%s\n" (1- at)
                           (ic-case state at "TAB") (ic-case state at "TAB TAB")
                           (ic-case state at "TAB TAB TAB") (ic-case state middle "TAB")))))))))

;;; corpus.el ends here
