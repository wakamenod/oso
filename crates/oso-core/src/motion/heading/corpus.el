;;; corpus.el --- Where Org's heading motions go, for oso's tests -*- lexical-binding: t -*-

;; Prints `corpus.txt': for each of a fixed list and a seeded random set of synthetic Org
;; documents, in several fold states, where each of `C-c C-n', `C-c C-p', `C-c C-f', `C-c C-b'
;; and `C-c C-u' takes point, with no count, 2, -1 and 0, from the start and the end of each
;; line that shows, the middle of each heading's line, and the end of the text. Keys go through
;; `execute-kbd-macro', so Emacs's point adjustment runs as after a typed key. Offsets are
;; 0-based bytes (the documents are ASCII). Run it in a scratch directory, with no init file and
;; a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `keys K1,K2,...', the keys in the order the results come; `doc TEXT' (line breaks
;; written `\n'); `state NAME RUNS', the hidden runs as `START-END'; then `FROM TO...', one
;; result for each key, `TO!b' when it signalled "Before first heading" and `TO!t' when it
;; signalled "Already at top level of the outline".

(require 'org)

(defun mc-runs ()
  (let ((pos (point-min)) (out nil))
    (while (< pos (point-max))
      (let ((next (next-single-char-property-change pos 'invisible)))
        (when (get-char-property pos 'invisible)
          (push (format "%d-%d" (1- pos) (1- next)) out))
        (setq pos next)))
    (mapconcat #'identity (nreverse out) " ")))

(defun mc-random-doc ()
  (let ((parts nil) (n (+ 1 (random 8))))
    (when (zerop (random 3)) (push "intro\n" parts))
    (dotimes (_ n)
      (push (concat (make-string (1+ (random 4)) ?*) " H" (number-to-string (random 100))
                    (nth (random 5) '("" "" "" " :t:" " :ARCHIVE:"))
                    "\n")
            parts)
      (dotimes (_ (random 3))
        (push (pcase (random 8)
                (0 ":PROPERTIES:\n:K: v\n:END:\n")
                (1 "#+begin_src sh\necho\n#+end_src\n")
                (2 "\n")
                (3 "*bold* text\n")
                (4 "- item\n")
                (_ "some text\n"))
              parts)))
    (let ((text (apply #'concat (nreverse parts))))
      (if (zerop (random 4)) (substring text 0 -1) text))))

(defun mc-state (name)
  "Puts the buffer in state NAME."
  (org-fold-show-all)
  (pcase name
    ("all" nil)
    ("overview" (org-cycle-overview))
    ("contents" (org-cycle-content))
    ("open" (let ((org-startup-folded 'content)) (org-cycle-set-startup-visibility)))
    (_ (let ((heading (string-to-number name)))
         (let ((org-startup-folded 'content)) (org-cycle-set-startup-visibility))
         (goto-char (1+ heading))
         (let ((last-command 'other) (this-command 'org-cycle)) (org-cycle))))))

(defun mc-run (keys)
  (let ((err nil))
    (condition-case e (execute-kbd-macro (kbd keys))
      (error (setq err (error-message-string e))))
    err))

(defconst mc-keys
  (let (all)
    (dolist (key '("C-c C-n" "C-c C-p" "C-c C-f" "C-c C-b" "C-c C-u"))
      (dolist (prefix '("" "C-u 2 " "C-u - " "C-u 0 "))
        (push (concat prefix key) all)))
    (nreverse all)))

(defun mc-starts ()
  "The places to start from: the start, middle and end of each line that shows, and the end."
  (let (starts)
    (save-excursion
      (goto-char (point-min))
      (while (not (eobp))
        (let ((bol (point)) (eol (line-end-position)))
          (dolist (at (if (looking-at-p "\\*+ ")
                          (list bol (+ bol (/ (- eol bol) 2)) eol)
                        (list bol eol)))
            (unless (or (invisible-p at) (memq at starts)) (push at starts))))
        (forward-line 1)))
    (unless (memq (point-max) starts) (push (point-max) starts))
    (sort starts #'<)))

(random "oso-org-motion")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(princ (format "keys %s\n" (mapconcat #'identity mc-keys ",")))
(set-buffer (get-buffer-create "corpus.org"))
(switch-to-buffer (current-buffer))
(dolist (text (append '("intro\n* A\na\n** A1\nx\n*** A11\ny\n** A2\nz\n* B\nb\n** B1\nw\n"
                        "* A\n#+begin_src sh\n* x\n#+end_src\n** B\n"
                        "*** deep\n* top\n** mid\n"
                        "* A\nbody"
                        "no heading\nat all\n")
                      (let (docs) (dotimes (_ 24) (push (mc-random-doc) docs)) docs)))
  (erase-buffer) (insert text)
  (let ((org-startup-folded 'showall)) (org-mode))
  (princ (format "doc %s\n" (replace-regexp-in-string "\n" "\\\\n" text)))
  (let ((headings nil))
    (goto-char (point-min))
    (while (re-search-forward "^\\*+ " nil t) (push (1- (line-beginning-position)) headings))
    (dolist (state (append '("all" "overview" "contents" "open")
                           (when headings (list (number-to-string (nth (random (length headings)) headings))))))
      (mc-state state)
      (princ (format "state %s %s\n" state (mc-runs)))
      (dolist (from (mc-starts))
        (princ (format "%d" (1- from)))
        (dolist (keys mc-keys)
          (mc-state state)
          (goto-char from)
          (let ((err (mc-run keys)))
            (princ (format " %d%s" (1- (point))
                           (pcase err
                             ('nil "")
                             ("Before first heading" "!b")
                             ("Already at top level of the outline" "!t")
                             (_ (error "Unknown error: %s" err)))))))
        (princ "\n")))))

;;; corpus.el ends here
