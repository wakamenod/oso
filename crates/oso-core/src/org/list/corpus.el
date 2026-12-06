;;; corpus.el --- Where Org's plain list items end, for oso's tests -*- lexical-binding: t -*-

;; Prints `corpus.txt': for each of a fixed list and a seeded random set of synthetic Org
;; documents, every plain list item as Org's `org-list-struct' reads it: where its line starts,
;; its indentation, where it ends, where it ends before the blank lines it ends with, and where
;; its first child starts. Offsets are 0-based bytes (the documents are ASCII). Run it in a
;; scratch directory, with no init file and a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `doc TEXT' (line breaks written `\n', tabs `\t'); then `START IND END BEFORE CHILD'
;; for each item in order, `-' for no child.

(require 'org)

(defun it-pick (list) (nth (random (length list)) list))

(defun it-line ()
  "One random line of a document with lists."
  (let ((indent (make-string (it-pick '(0 0 0 1 2 2 3 4 5 6)) ?\s)))
    (pcase (random 20)
      ((or 0 1 2 3 4 5) (concat indent (it-pick '("- " "+ " "* " "1. " "2) " "10. " "- [ ] ")) "item"))
      ((or 6 7) (concat indent "text"))
      ((or 8 9) "")
      (10 "* H")
      (11 "text at the margin")
      (12 (concat indent (it-pick '("-" "- " "-x" "+" "1." "1.x"))))
      (13 (concat "\t" (it-pick '("- tab item" "body"))))
      (14 (concat indent "#+begin_src sh\n" indent "- in src\n" indent "#+end_src"))
      (15 (concat indent "#+begin_example\n- in example\n" indent "#+end_example"))
      (16 (concat indent ":LOG:\n" indent "- in drawer\n" indent "  more\n" indent ":END:"))
      (17 (concat indent "#+begin_quote\n" indent "- in quote\n" indent "#+end_quote"))
      (18 (concat indent "- item\n" indent "  - child\n" indent "    body"))
      (_ (concat indent "  body")))))

(defun it-doc ()
  (let (lines)
    (dotimes (_ (+ 3 (random 12))) (push (it-line) lines))
    (concat (mapconcat #'identity (nreverse lines) "\n") (if (zerop (random 4)) "" "\n"))))

(random "oso-org-items")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(dolist (text (append '("- a\n  b\n\n  c\n\n\n  d\n- e\n"
                        "- a\nb\n- c\n"
                        "- a\n - b\n  - c\n   x\n - d\ny\n"
                        "  - a\n  text at bullet column\n  - b\n"
                        "- a\n  #+begin_src sh\n- not an item\n  #+end_src\n- b\n"
                        "- a\n#+begin_example\n- x\n#+end_example\n- b\n"
                        "1. a\n2) b\n   - c\n10. d\n* H\n- e\n"
                        "- a\n  :LOG:\n  - in drawer\n  :END:\n- b\n"
                        "- a\n\t- tab child\n- b\n"
                        "-\n- \n-x\n- y\n")
                      (let (docs) (dotimes (_ 300) (push (it-doc) docs)) (nreverse docs))))
  (with-temp-buffer
    (insert text)
    (let ((org-startup-folded 'showeverything)) (org-mode))
    (princ (format "doc %s\n" (replace-regexp-in-string
                               "\t" "\\\\t" (replace-regexp-in-string "\n" "\\\\n" text))))
    (goto-char (point-min))
    (while (not (eobp))
      (when (org-at-item-p)
        (let* ((struct (org-list-struct))
               (item (line-beginning-position))
               (child (org-list-has-child-p item struct)))
          (princ (format "%d %d %d %d %s\n" (1- item) (org-list-get-ind item struct)
                         (1- (org-list-get-item-end item struct))
                         (1- (org-list-get-item-end-before-blank item struct))
                         (if child (1- child) "-")))))
      (forward-line 1))))

;;; corpus.el ends here
