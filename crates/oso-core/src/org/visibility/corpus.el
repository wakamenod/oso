;;; corpus.el --- What Org hides, for oso's tests of its Org visibility -*- lexical-binding: t -*-

;; Prints `corpus.txt': for each of a fixed list and a seeded random set of synthetic Org
;; documents, the text Org hides after each visibility command the tests check, as `START-END'
;; byte ranges (0-based, end excluded; the documents are ASCII). Run it in a scratch directory,
;; with no init file and a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `doc TEXT' (line breaks written `\n'), then for it
;; - `open': opened, with `org-startup-folded' set to `content' and its `#+STARTUP' words;
;; - `overview', `contents', `all': `S-TAB' once, twice and three times from all shown;
;; - `levels2': `C-u 2 S-TAB' (`org-shifttab' with 2) from all shown;
;; - `startup-WORD': opened with `org-startup-folded' set to WORD, its `#+STARTUP' words first;
;; - `tab HEADING N': `TAB' N times on the heading at offset HEADING, from all shown but the
;;   drawers;
;; - `tabc HEADING': `TAB' once on that heading, from `open'.

(require 'org)

(defun corpus-runs ()
  "The hidden runs of the buffer, as `START-END' words."
  (let ((pos (point-min)) (out nil))
    (while (< pos (point-max))
      (let ((next (next-single-char-property-change pos 'invisible)))
        (when (get-char-property pos 'invisible)
          (push (format "%d-%d" (1- pos) (1- next)) out))
        (setq pos next)))
    (mapconcat #'identity (nreverse out) " ")))

(defun corpus-random-doc ()
  "A random Org document of headings, drawers, blocks, text and blank lines."
  (let ((parts nil) (n (+ 1 (random 7))))
    (when (zerop (random 3)) (push "intro\n" parts))
    (when (zerop (random 3))
      (push (concat "#+STARTUP: "
                    (nth (random 7) '("overview" "content" "showall" "show2levels"
                                      "showeverything" "fold" "nofold"))
                    " "
                    (nth (random 6) '("hideblocks" "nohideblocks" "hidedrawers"
                                      "nohidedrawers" "" ""))
                    "\n")
            parts))
    (dotimes (_ n)
      (push (concat (make-string (1+ (random 3)) ?*) " H" (number-to-string (random 100))
                    (nth (random 6) '("" "" "" " :t:" " :ARCHIVE:" " :t:ARCHIVE:"))
                    "\n")
            parts)
      (dotimes (_ (random 3))
        (push (pcase (random 6)
                (0 ":PROPERTIES:\n:K: v\n:END:\n")
                (1 "#+begin_src sh\necho\n#+end_src\n")
                (2 "\n")
                (3 "  \n")
                (_ "text\n"))
              parts))
      (dotimes (_ (random 3)) (push "\n" parts)))
    (let ((text (apply #'concat (nreverse parts))))
      (if (zerop (random 4)) (substring text 0 -1) text))))

(defun corpus-fresh (text)
  "A new buffer holding TEXT, so that no local variable of an earlier case is left."
  (when (get-buffer "corpus") (kill-buffer "corpus"))
  (set-buffer (get-buffer-create "corpus"))
  (insert text))

(defun corpus-shown (text)
  "A new Org buffer holding TEXT, all of it shown."
  (corpus-fresh text)
  (let ((org-startup-folded nil)) (org-mode))
  (org-fold-show-all)
  (goto-char (point-min)))

(defun corpus-global-cycle (times)
  "`S-TAB' TIMES times in a row."
  (dotimes (i times)
    (let ((last-command (if (> i 0) 'org-global-cycle 'other))
          (this-command 'org-global-cycle))
      (org-global-cycle))))

(defun corpus-print (label)
  (princ (format "%s %s\n" label (corpus-runs))))

(random "oso-org-visibility")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(dolist (text (append '("** A\nx\n* B\ny\n** C\nz\n\n\n** D\n"
                        "* A\n:LOG:\nl\n:END:\n\n\n* B\n"
                        "intro\n:PROPERTIES:\n:K: v\n:END:\n* A\n"
                        "* A\n\n\n\n"
                        "* A\n  \n\t\n** B\n")
                      (let (docs) (dotimes (_ 60) (push (corpus-random-doc) docs)) docs)))
  (princ (format "doc %s\n" (replace-regexp-in-string "\n" "\\\\n" text)))
  (corpus-fresh text)
  (let ((org-startup-folded 'content)) (org-mode))
  (corpus-print "open")
  (corpus-shown text) (corpus-global-cycle 1) (corpus-print "overview")
  (corpus-global-cycle 2) (corpus-print "contents")
  (corpus-global-cycle 3) (corpus-print "all")
  (corpus-shown text) (org-shifttab 2) (corpus-print "levels2")
  (dolist (word '(overview content showall show2levels show3levels showeverything))
    (corpus-shown text)
    (let ((org-startup-folded word))
      (org-set-regexps-and-options)
      (org-cycle-set-startup-visibility))
    (corpus-print (format "startup-%s" word)))
  (corpus-shown text)
  (while (re-search-forward "^\\*+ " nil t)
    (let ((heading (line-beginning-position)))
      (corpus-shown text) (org-cycle-hide-drawers 'all)
      (dotimes (i 3)
        (goto-char heading)
        (let ((last-command (if (> i 0) 'org-cycle 'other)) (this-command 'org-cycle))
          (org-cycle))
        (corpus-print (format "tab %d %d" (1- heading) (1+ i))))
      (corpus-fresh text)
      (let ((org-startup-folded 'content)) (org-mode))
      (goto-char heading)
      (let ((last-command 'other) (this-command 'org-cycle)) (org-cycle))
      (corpus-print (format "tabc %d" (1- heading)))
      (goto-char heading)
      (end-of-line))))

;;; corpus.el ends here
