;;; corpus.el --- the glyphs org-modern draws Org's stars and bullets as, on generated documents -*- lexical-binding: t -*-

;; Prints, for documents written here and generated from a fixed seed, the characters
;; org-modern draws in place of a heading's stars and a list's bullets, with the options
;; ADR 0240 follows: `org-modern-star' `replace', `org-modern-hide-stars' " " and
;; `org-modern-list' drawing `+' and `-' as ◦ and `*' as •, its other features off. Each
;; document is printed with `org-indent-mode' on, which turns org-modern's hiding of leading
;; stars off, and with it off. org-modern is not part of Emacs: ORG_MODERN names the
;; directory that holds its `org-modern.el' (and COMPAT that of `compat', if Emacs lacks it).
;; Run as
;;
;;   HOME=$(mktemp -d) ORG_MODERN=... emacs -Q --batch -l corpus.el > corpus.txt
;;
;; CORPUS_COUNT sets how many documents are generated (400).
;;
;; Output, one record a line; texts escape `\' as `\\', newlines as `\n' and tabs as `\t':
;;
;;   doc TEXT         a document
;;   indented GLYPHS  with `org-indent-mode' on: each line that has some, 0-based, as
;;                    LINE:AT=GLYPH,AT=GLYPH, space-separated, AT the character's index in its
;;                    line; a hidden star's glyph is `_'
;;   plain GLYPHS     the same with `org-indent-mode' off

(require 'org)
(require 'cl-lib)
(dolist (variable '("ORG_MODERN" "COMPAT"))
  (when (getenv variable) (add-to-list 'load-path (getenv variable))))
(require 'org-modern)

(setq org-modern-star 'replace
      org-modern-hide-stars " "
      org-modern-list '((?+ . "◦") (?- . "◦") (?* . "•"))
      org-modern-checkbox nil org-modern-todo nil org-modern-priority nil org-modern-tag nil
      org-modern-timestamp nil org-modern-progress nil org-modern-statistics nil
      org-modern-keyword nil org-modern-block-name nil org-modern-block-fringe nil
      org-modern-table nil org-modern-horizontal-rule nil org-modern-footnote nil
      org-modern-internal-target nil org-modern-radio-target nil
      org-indent-indentation-per-level 2
      org-indent-mode-turns-on-hiding-stars nil
      org-startup-folded 'showall)
(add-hook 'org-mode-hook #'org-modern-mode)

(defun corpus-escape (text)
  (replace-regexp-in-string
   "\t" "\\\\t"
   (replace-regexp-in-string "\n" "\\\\n" (replace-regexp-in-string "\\\\" "\\\\\\\\" text))))

(defun corpus-glyphs (text indented)
  "The glyphs of TEXT's stars and bullets, as org-modern draws them with `org-indent-mode'
on if INDENTED."
  (with-temp-buffer
    (insert text)
    (let ((inhibit-message t) (org-startup-indented indented)) (org-mode))
    (font-lock-ensure)
    (let ((out '()) (line 0))
      (goto-char (point-min))
      (while (not (eobp))
        (let ((bol (point)) (eol (line-end-position)) (found '()))
          (dotimes (at (- eol bol))
            (let* ((char (char-after (+ bol at)))
                   (display (get-text-property (+ bol at) 'display)))
              (when (and (memq char '(?* ?- ?+)) (stringp display))
                (push (format "%d=%s" at (if (string= display " ") "_" display)) found))))
          (when found
            (push (format "%d:%s" line (mapconcat #'identity (nreverse found) ",")) out)))
        (setq line (1+ line))
        (forward-line 1))
      (mapconcat #'identity (nreverse out) " "))))

;;; Generated documents

(defvar corpus-words '("alpha" "beta" "x" "more words" "end." "- dash" "+ plus" "* star"))

(defun corpus-pick (list) (nth (random (length list)) list))

(defun corpus-blanks ()
  (corpus-pick '("" "" "" " " "  " "   " "    " "\t" " \t" "\t  ")))

(defun corpus-heading ()
  (concat (make-string (1+ (random 8)) ?*) (corpus-pick '(" " " " " " "\t" ""))
          (corpus-pick '("" "TODO ")) (corpus-pick corpus-words)))

(defun corpus-item (indent)
  (concat indent
          (corpus-pick '("- " "+ " "* " "-\t" "+\t" "*\t" "1. " "2) " "- [ ] " "- [X] "
                         "-" "+" "*" "--" "-x" "+x" "*x" "-  " "*  "))
          (corpus-pick (append corpus-words '("term :: desc" "")))))

(defun corpus-block ()
  (let ((name (corpus-pick '("src sh" "src" "example" "export html" "comment" "quote" "verse"
                             "center" "note")))
        (indent (corpus-blanks)))
    (concat indent (corpus-pick '("#+begin_" "#+BEGIN_")) name "\n"
            (corpus-pick (list "* heading inside\n" "** deeper inside\n" "" "- item inside\n"
                               "  + nested inside\n" "  * star inside\n"))
            (corpus-item (corpus-blanks)) "\n"
            (if (zerop (random 8)) "" (concat indent "#+end_" (car (split-string name " ")) "\n")))))

(defun corpus-line ()
  (pcase (random 13)
    ((or 0 1 2) (concat (corpus-heading) "\n"))
    ((or 3 4 5 6) (concat (corpus-item (corpus-blanks)) "\n"))
    ((or 7 8) (corpus-block))
    (9 (corpus-pick '(":PROPERTIES:\n:ID: x\n:END:\n" ":LOGBOOK:\n- note\n:END:\n"
                      "# - comment\n" ": - fixed\n" "#+TITLE: t\n" "| - | + |\n")))
    (10 (concat (corpus-blanks) "\n"))
    (_ (concat (corpus-blanks) (corpus-pick corpus-words) "\n"))))

(defun corpus-document ()
  (let ((text (apply #'concat (cl-loop repeat (+ 3 (random 25)) collect (corpus-line)))))
    (if (zerop (random 6)) (string-trim-right text "\n") text)))

(defvar corpus-written
  '("* One\n** Two\n*** Three\n**** Four\n***** Five\n****** Six\n"
    "- dash\n  + plus\n    * star\n      - deep\n+ top\n1. one\n   - under\n-\n- \n-\tx\n* heading\n"
    "* H\n#+begin_src sh\n- src\n* star\n#+end_src\n#+begin_example\n- ex\n#+end_example\n#+begin_export html\n- export\n#+end_export\n#+begin_comment\n- comment\n#+end_comment\n#+begin_verse\n- verse\n#+end_verse\n#+begin_quote\n- quote\n#+end_quote\n#+begin_center\n- center\n#+end_center\n:LOGBOOK:\n- drawer\n:END:\n"
    "#+begin_src sh\n- unclosed\n* Next\n- after\n"
    "*\n**\n* \n*x\n** x\n"
    ""))

(let ((count (string-to-number (or (getenv "CORPUS_COUNT") "400"))))
  (random "oso-org-glyphs")
  (dolist (text (append corpus-written (cl-loop repeat count collect (corpus-document))))
    (princ (format "doc %s\n" (corpus-escape text)))
    (princ (format "indented %s\n" (corpus-glyphs text t)))
    (princ (format "plain %s\n" (corpus-glyphs text nil)))))
