;;; tables.el --- what org-modern draws Org's table rows and rules as, on generated documents -*- lexical-binding: t -*-

;; Prints, for documents written here and generated from a fixed seed, which characters of
;; table rows and rules org-modern draws in place of the text, with the options ADR 0240
;; follows: `org-modern-table' on with `org-modern-table-vertical' 1, `org-modern-table-horizontal'
;; and `org-modern-horizontal-rule' as they come, its other features off. org-modern is not part
;; of Emacs: ORG_MODERN names the directory that holds its `org-modern.el' (and COMPAT that of
;; `compat', if Emacs lacks it). Run as
;;
;;   HOME=$(mktemp -d) ORG_MODERN=... emacs -Q --batch -l tables.el > tables.txt
;;
;; CORPUS_COUNT sets how many documents are generated (400).
;;
;; Output, one record a line; texts escape `\' as `\\', newlines as `\n' and tabs as `\t':
;;
;;   doc TEXT     a document
;;   cells KINDS  each line that has some, 0-based, as LINE:AT=KIND,AT=KIND, space-separated,
;;                AT the character's index in its line, KIND what is drawn there:
;;                B  a 1-pixel vertical line (a bar)
;;                1  a 1-pixel space (a bar of a table's last separator row)
;;                w  a space under an overline (a separator row's line)
;;                _  a space under a rule's underline, for a dash (its blanks are left out)

(require 'org)
(require 'cl-lib)
(dolist (variable '("ORG_MODERN" "COMPAT"))
  (when (getenv variable) (add-to-list 'load-path (getenv variable))))
(require 'org-modern)

(setq org-modern-table-vertical 1
      org-modern-star nil org-modern-list nil
      org-modern-checkbox nil org-modern-todo nil org-modern-priority nil org-modern-tag nil
      org-modern-timestamp nil org-modern-progress nil org-modern-statistics nil
      org-modern-keyword nil org-modern-block-name nil org-modern-block-fringe nil
      org-modern-footnote nil org-modern-internal-target nil org-modern-radio-target nil
      org-startup-folded 'showall)
(add-hook 'org-mode-hook #'org-modern-mode)

(defun tables-escape (text)
  (replace-regexp-in-string
   "\t" "\\\\t"
   (replace-regexp-in-string "\n" "\\\\n" (replace-regexp-in-string "\\\\" "\\\\\\\\" text))))

(defun tables-kind (at)
  "What is drawn at AT, as a KIND of the output, or nil for the character itself."
  (let ((display (get-text-property at 'display))
        (face (flatten-tree (get-text-property at 'face))))
    (cond ((null display) nil)
          ((equal display " ") (unless (memq (char-after at) '(?\s ?\t)) "_"))
          ((and (eq (car-safe display) 'space) (equal (plist-get (cdr display) :width) '(1)))
           (if (memq :inverse-video face) "B" "1"))
          ((eq (car-safe display) 'space) "w")
          (t (format "%S" display)))))

(defun tables-cells (text)
  "The kinds of TEXT's table and rule characters, as org-modern draws them."
  (with-temp-buffer
    (insert text)
    (let ((inhibit-message t)) (org-mode))
    (font-lock-ensure)
    (let ((out '()) (line 0))
      (goto-char (point-min))
      (while (not (eobp))
        (let ((bol (point)) (eol (line-end-position)) (found '()))
          (dotimes (at (- eol bol))
            (let ((kind (tables-kind (+ bol at))))
              (when kind (push (format "%d=%s" at kind) found))))
          (when found
            (push (format "%d:%s" line (mapconcat #'identity (nreverse found) ",")) out)))
        (setq line (1+ line))
        (forward-line 1))
      (mapconcat #'identity (nreverse out) " "))))

;;; Generated documents

(defun tables-pick (list) (nth (random (length list)) list))

(defun tables-blanks () (tables-pick '("" "" "" "" " " "  " "\t" " \t")))

(defun tables-cell ()
  (tables-pick '(" a " " " "" "x" " bb " "-" " - " "+" " + " "-+-" " -+- " "|" "--" "é" " 漢 "
                 " =" "a|b" "  ")))

(defun tables-row ()
  (let ((blanks (tables-blanks))
        (row (concat "|" (mapconcat #'identity
                                    (cl-loop repeat (1+ (random 4)) collect (tables-cell)) "|")
                     (tables-pick '("|" "|" "|" "" " |" "|x"))
                     (tables-pick '("" "" "" " " "  " "\t")))))
    ;; A separator's: spaces only before it, as in `tables-separator'.
    (concat (if (string-prefix-p "|-" row) (string-replace "\t" " " blanks) blanks) row)))

(defun tables-separator ()
  ;; Spaces only before it: oso draws a tab there as a tab (ADR 0240).
  (concat (tables-pick '("" "" "" " " "  ")) "|"
          (tables-pick '("---+---" "-" "--" "-+-" "--+--|---" "-x-" "----" "-|-" "--+--+--"
                         "- -" "-+" "-é-" "---|"))
          (tables-pick '("|" "|" "|" "" "+"))
          (tables-pick '("" "" " "))))

(defun tables-table ()
  (apply #'concat
         (cl-loop repeat (1+ (random 5))
                  collect (concat (if (zerop (random 3)) (tables-separator) (tables-row)) "\n"))))

(defun tables-rule ()
  (concat (tables-blanks) (make-string (+ 3 (random 5)) ?-) (tables-pick '("" "" "" " " "x"))
          "\n"))

(defun tables-line ()
  (pcase (random 11)
    ((or 0 1 2 3) (tables-table))
    ((or 4 5) (tables-rule))
    (6 (tables-pick '("* Heading\n" "** Deeper\n" "text\n" "\n" "#+TBLFM: $1=2\n")))
    (7 (concat (tables-pick '("#+begin_src sh" "#+begin_quote" "#+begin_example" "#+BEGIN_SRC"))
               "\n" (tables-table) (tables-rule)
               (tables-pick '("#+end_src\n" "#+end_quote\n" "#+end_example\n" ""))))
    (8 "- item\n")
    (_ (concat (tables-blanks) "words\n"))))

(defun tables-document ()
  (let ((text (apply #'concat (cl-loop repeat (+ 1 (random 12)) collect (tables-line)))))
    (if (zerop (random 4)) (string-trim-right text "\n") text)))

(defvar tables-written
  '("| a | b |\n|---+---|\n| c | d |\n|---+---|\n"
    "| |\n||\n|-|\n| a|b |\n|a |\n|--+--|\n"
    "  | x |  \n| x | y\n|-x-|\n|--+--|---|\n|----|"
    "-----\n  -----\n----\n------ \n-----"
    "#+begin_src\n| a |\n-----\n#+end_src\n#+begin_quote\n| a |\n-----\n#+end_quote\n"
    "|-\n| a |\n|=-=|\n| -+- |\n"
    "|---|\n  | x |\n|---|\n\n|---|\n"))

(let ((count (string-to-number (or (getenv "CORPUS_COUNT") "400"))))
  (random "oso-org-tables")
  (dolist (text (append tables-written (cl-loop repeat count collect (tables-document))))
    (princ (format "doc %s\n" (tables-escape text)))
    (princ (format "cells %s\n" (tables-cells text)))))
