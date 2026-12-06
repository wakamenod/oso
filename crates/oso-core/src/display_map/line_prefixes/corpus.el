;;; corpus.el --- the prefixes `org-indent-mode' gives lines, on generated documents -*- lexical-binding: t -*-

;; Prints, for documents written here and generated from a fixed seed, the `line-prefix' and
;; `wrap-prefix' Org 9.8's `org-indent-mode' gives each line, with 2 columns a level and the
;; heading's stars shown (`org-indent-mode-turns-on-hiding-stars' nil), as the author has it.
;; For some documents it then makes random edits and prints the prefixes again, as Org's
;; after-change refresh leaves them and as a fresh pass gives them. Run as
;;
;;   HOME=$(mktemp -d) emacs -Q --batch -l corpus.el > corpus.txt
;;
;; CORPUS_COUNT sets how many documents are generated (300), CORPUS_EDITED how many of them
;; are edited (100). With CORPUS_HIDING=1, Org's own default of hiding the stars is kept, for
;; the record only.
;;
;; Output, one record a line; texts escape `\' as `\\', newlines as `\n' and tabs as `\t':
;;
;;   doc TEXT            a document
;;   face FACE           the face of every prefix character of the document, if one only
;;   lines PREFIXES      each row's prefixes, 0-based, space-separated as LINE/WRAP: the
;;                       lengths of its `line-prefix' and `wrap-prefix', `*' after a length
;;                       whose characters are stars
;;   edit AT DELETE TEXT an edit: at offset AT (0-based), DELETE characters removed and TEXT
;;                       inserted
;;   after PREFIXES      the prefixes after the edits so far, as Org's refresh left them
;;   fresh PREFIXES      the same, from a fresh pass over the edited text

(require 'org)
(require 'org-indent)
(require 'cl-lib)

(setq org-indent-indentation-per-level 2)
(setq org-indent-mode-turns-on-hiding-stars (and (getenv "CORPUS_HIDING") t))

(defun corpus-escape (text)
  (replace-regexp-in-string
   "\t" "\\\\t"
   (replace-regexp-in-string "\n" "\\\\n" (replace-regexp-in-string "\\\\" "\\\\\\\\" text))))

(defun corpus-load (text)
  (switch-to-buffer (get-buffer-create "corpus.org"))
  (let ((inhibit-message t))
    (when (bound-and-true-p org-indent-mode) (org-indent-mode -1))
    (erase-buffer)
    (insert text)
    (org-mode)
    (org-indent-mode 1)
    (org-indent-add-properties (point-min) (point-max))))

(defun corpus-length (prefix)
  (if (null prefix) "0"
    (concat (number-to-string (length prefix))
            (if (and (> (length prefix) 0) (string-match-p "\\`\\*+\\'" prefix)) "*" ""))))

(defun corpus-prefixes ()
  "Each row's prefixes, the text's rows as `\\n' splits it: an empty last one after a final
line break has no character, and so no prefix, as Emacs draws it."
  (let ((out '()))
    (save-excursion
      (goto-char (point-min))
      (dotimes (_ (length (split-string (buffer-string) "\n")))
        (push (format "%s/%s"
                      (corpus-length (get-text-property (point) 'line-prefix))
                      (corpus-length (get-text-property (point) 'wrap-prefix)))
              out)
        (forward-line 1)))
    (mapconcat #'identity (nreverse out) " ")))

(defun corpus-faces ()
  (let ((faces '()))
    (save-excursion
      (goto-char (point-min))
      (while (not (eobp))
        (dolist (property '(line-prefix wrap-prefix))
          (let ((prefix (get-text-property (point) property)))
            (dotimes (i (length prefix))
              (cl-pushnew (get-text-property i 'face prefix) faces :test #'equal))))
        (forward-line 1)))
    (if (= (length faces) 1) (format "%S" (car faces)) (format "%S" faces))))

;;; Generated documents

(defvar corpus-words '("alpha" "beta" "gamma" "delta" "text" "line" "x" "more words" "end."))

(defun corpus-pick (list) (nth (random (length list)) list))

(defun corpus-blanks ()
  (corpus-pick '("" "" "" " " "  " "   " "    " "\t" " \t" "\t  " "      ")))

(defun corpus-heading ()
  (concat (make-string (1+ (random 8)) ?*) " "
          (corpus-pick '("" "TODO " "DONE ")) (corpus-pick corpus-words)
          (corpus-pick '("" "" " :tag:"))))

(defun corpus-not-heading ()
  (corpus-pick '("*bold* start" "*" "**" "*\tx" " * indented star" "***" "*x" ",* quoted")))

(defun corpus-item (indent)
  (concat indent
          (corpus-pick '("- " "+ " "* " "1. " "2) " "10. " "- [ ] " "- [X] " "1. [@3] " "- " "-"))
          (corpus-pick (append corpus-words '("term :: desc" "")))))

(defun corpus-block ()
  (let ((name (corpus-pick '("src sh" "src org" "example" "quote" "verse" "center")))
        (indent (corpus-blanks)))
    (concat indent "#+begin_" name "\n"
            (corpus-pick (list "* heading inside\n" "" "  code\n" "\tcode\n" "- item inside\n"))
            (corpus-blanks) (corpus-pick corpus-words) "\n"
            indent "#+end_" (car (split-string name " ")) "\n")))

(defun corpus-line ()
  (pcase (random 14)
    ((or 0 1) (concat (corpus-heading) "\n"))
    (2 (concat (corpus-not-heading) "\n"))
    ((or 3 4) (concat (corpus-item (corpus-blanks)) "\n"))
    (5 (corpus-block))
    (6 ":PROPERTIES:\n:ID: x\n:END:\n")
    (7 (concat (corpus-pick '("| a | b |" "|---+---|" ": fixed" "# comment" "#+TITLE: t"
                              "[fn:1] note" "SCHEDULED: <2024-01-01 Mon>" ":LOGBOOK:\n:END:"))
               "\n"))
    (8 (concat (corpus-blanks) "\n"))
    (9 (concat (corpus-blanks) (mapconcat #'identity
                                          (cl-loop repeat (+ 20 (random 30))
                                                   collect (corpus-pick corpus-words))
                                          " ")
               "\n"))
    (_ (concat (corpus-blanks) (corpus-pick corpus-words) "\n"))))

(defun corpus-document ()
  (let ((text (apply #'concat (cl-loop repeat (+ 3 (random 25)) collect (corpus-line)))))
    (if (zerop (random 6)) (string-trim-right text "\n") text)))

(defvar corpus-written
  '("intro\n* One\nbody\n  indented body\n** Two\n- item\n  more\n*** Three\n#+begin_src sh\necho\n#+end_src\n* Back\ntext\n"
    "*** Deep first\nx\n* Up\n:PROPERTIES:\n:A: 1\n:END:\n"
    "* A\n1. one\n   two\n2) x\n- [ ] box\n- term :: desc\n+ plus\n\n\t tabbed\n   \n*** Jump\nbody\n#+begin_src org\n* not a heading?\n#+end_src\nafter\n*bold* start\n**\n*\n"
    "* A\n- a\n  - b\n    deep\n| t | u |\n: fixed\n# comment\n[fn:1] note\n"
    "no heading at all\n  indented\n- item\n"
    "* A"
    "* A\nbody without a final break"
    ""))

;;; Edits

(defun corpus-edit ()
  "Makes one random edit and returns it as (AT DELETE TEXT)."
  (let* ((lines (count-lines (point-min) (point-max)))
         (row (random (max 1 lines))))
    (goto-char (point-min))
    (forward-line row)
    (let ((bol (point)) (eol (line-end-position)))
      (pcase (random 7)
        (0 (list bol 0 (concat (corpus-heading) "\n")))
        (1 (if (looking-at "\\*+ ") (list bol 0 "*") (list bol 0 "* ")))
        (2 (if (looking-at "\\*\\*+ ") (list bol 1 "")
             (if (looking-at "\\* ") (list (1+ bol) 1 "") (list bol 0 "  "))))
        (3 (if (looking-at "[ \t]+") (list bol 1 "") (list bol 0 "\t")))
        (4 (list bol 0 "- "))
        (5 (if (< eol (point-max)) (list eol 1 " ") (list eol 0 "\n")))
        (_ (list (+ bol (random (1+ (- eol bol)))) 0 "\n"))))))

(defun corpus-apply (edit)
  (let ((inhibit-message t))
    (pcase-let ((`(,at ,delete ,text) edit))
      (goto-char at)
      (delete-char delete)
      (insert text)
      ;; Org's after-change refresh (`org-indent-refresh-maybe') runs as the text changes.
      nil)))

;;; Output

(defun corpus-document-records (text edits)
  (corpus-load text)
  (princ (format "doc %s\n" (corpus-escape text)))
  (princ (format "face %s\n" (corpus-faces)))
  (princ (format "lines %s\n" (corpus-prefixes)))
  (dotimes (_ edits)
    (let ((edit (corpus-edit)))
      (princ (format "edit %d %d %s\n" (1- (nth 0 edit)) (nth 1 edit) (corpus-escape (nth 2 edit))))
      (corpus-apply edit)
      (princ (format "after %s\n" (corpus-prefixes)))
      (let ((edited (buffer-string)) (point (point)))
        (with-temp-buffer
          (insert edited)
          (let ((inhibit-message t)) (org-mode) (org-indent-mode 1))
          (org-indent-add-properties (point-min) (point-max))
          (princ (format "fresh %s\n" (corpus-prefixes))))
        (goto-char point)))))

(let ((count (string-to-number (or (getenv "CORPUS_COUNT") "300")))
      (edited (string-to-number (or (getenv "CORPUS_EDITED") "100"))))
  (random "oso-org-line-prefixes")
  (dolist (text corpus-written) (corpus-document-records text 0))
  (dotimes (index count)
    (corpus-document-records (corpus-document) (if (< index edited) 5 0))))
