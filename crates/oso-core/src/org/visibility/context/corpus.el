;;; corpus.el --- What Org's reveal shows, for oso's tests -*- lexical-binding: t -*-

;; Prints `corpus.txt': for each of a fixed list and a seeded random set of synthetic Org
;; documents, in several fold states, what Org hides after it shows the context at each place
;; with `org-fold-show-set-visibility', for the details `local', `ancestors' and `lineage', the
;; places being the start, the middle and the end of every line, hidden ones included. Offsets
;; are 0-based bytes (the documents are ASCII). Run it in a scratch directory, with no init file
;; and a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `doc TEXT' (line breaks written `\n'); `state NAME RUNS', the hidden runs as
;; `START-END'; then `AT LOCAL|ANCESTORS|LINEAGE', the runs after each, `-' for none. Then
;; `isearch' lines: `isearch STATE FROM STRING AT RUNS', what a real `C-s STRING RET' from FROM
;; leaves.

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

(random "oso-org-context")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(set-buffer (get-buffer-create "context.org"))
(switch-to-buffer (current-buffer))
(dolist (text (append '("* A\nbody a\n** A1\nx1\n:LOG:\nl\n:END:\n** A2\nx2\n*** A21\ny\n* B\nb\n"
                        "intro\n* A\n#+begin_src sh\necho\n#+end_src\n** A1\n\n\n** A2\n")
                      (let (docs) (dotimes (_ 20) (push (cx-random-doc) docs)) docs)))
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
      (dolist (at (cx-places))
        (princ (format "%d" (1- at)))
        (let ((sep " "))
          (dolist (detail '(local ancestors lineage))
            (cx-state state)
            (goto-char at)
            (org-fold-show-set-visibility detail)
            (princ (concat sep (cx-runs)))
            (setq sep "|")))
        (princ "\n")))))
;; Real isearch, from the start of the first document, for text inside folds.
(erase-buffer)
(insert "* A\nbody a\n** A1\nx1\n:LOG:\nl\n:END:\n** A2\nx2\n*** A21\ny\n* B\nb\n")
(let ((org-startup-folded 'showall)) (org-mode))
(princ "doc * A\\nbody a\\n** A1\\nx1\\n:LOG:\\nl\\n:END:\\n** A2\\nx2\\n*** A21\\ny\\n* B\\nb\\n\n")
(dolist (state '("open" "overview"))
  (dolist (string '("body" "x1" "l" "x2" "y" "b\n" "A21"))
    (cx-state state)
    (goto-char (point-min))
    (execute-kbd-macro (kbd (concat "C-s " (if (equal string "b\n") "b C-q C-j" string) " RET")))
    (let ((at (point)) (runs (cx-runs)))
      (cx-state state)
      (goto-char at)
      (org-fold-show-set-visibility 'lineage)
      (princ (format "isearch %s 0 %s %d %s%s\n" state
                     (if (equal string "b\n") "b\\n" string) (1- at) runs
                     (if (equal runs (cx-runs)) "" (concat " LINEAGE " (cx-runs))))))))

;;; corpus.el ends here
