;;; corpus.el --- What TAB at an empty heading's end does, for oso's tests -*- lexical-binding: t -*-

;; Prints `corpus.txt': for a fixed list and a seeded random set of synthetic Org documents
;; with one empty heading (stars, perhaps a TODO keyword, tags or trailing spaces, and no
;; title), what Org's `TAB' at that heading's line end does after one to five presses, each
;; run as one keyboard macro so that Org's `last-command' check sees the earlier ones: the
;; whole text after, where point is and what Org said or signalled, as `org-cycle-level'
;; changes the heading's level. Offsets are 0-based bytes (the documents are ASCII). Run it in
;; a scratch directory, with no init file and a scratch HOME:
;;
;;   HOME=$PWD emacs -Q --batch -l corpus.el > corpus.txt
;;
;; Lines: `doc TEXT' and `at N', the empty heading's line end; then `tab K POINT SAID TEXT'
;; for K presses (line breaks in TEXT and SAID written `\n', tabs `\t', SAID `-' for nothing,
;; spaces in SAID written `_'); then `stars K POINT SAID TEXT' for K presses with point right
;; after the stars, where Org's test finds the heading empty too.

(require 'org)

(defvar hc-said nil)
(advice-add 'message :around
            (lambda (f fmt &rest args)
              (when fmt (setq hc-said (apply #'format-message fmt args)))
              (apply f fmt args)))

(defun hc-escape (text)
  (replace-regexp-in-string "\t" "\\\\t" (replace-regexp-in-string "\n" "\\\\n" text)))

(defun hc-pick (list) (nth (random (length list)) list))

(defun hc-empty (level)
  (concat (make-string level ?*) " "
          (hc-pick '("" "" "" "TODO " "DONE " "TODO"))
          (hc-pick '("" "" "" " " "\t" ":tag:"))))

(defun hc-doc ()
  "A random outline with one empty heading, and where that heading's line ends."
  (let* ((count (+ 1 (random 6)))
         (empty (random count))
         (level 1) (lines nil) (at nil))
    (when (zerop (random 5)) (push "intro" lines))
    (dotimes (index count)
      (setq level (if (zerop index) (hc-pick '(1 1 2 3))
                    (max 1 (min 5 (+ level (hc-pick '(-2 -1 0 0 1 1 2)))))))
      (if (= index empty)
          (push (hc-empty level) lines)
        (push (concat (make-string level ?*) " H" (number-to-string index)) lines)
        (when (zerop (random 3)) (push "body" lines))))
    (let ((text (concat (mapconcat #'identity (nreverse lines) "\n")
                        (hc-pick '("\n" "\n" "")))))
      text)))

(defun hc-empty-line-end (text)
  "The end of the one heading line with no title."
  (let ((found nil))
    (with-temp-buffer
      (insert text)
      (let ((org-inhibit-startup t)) (org-mode))
      (goto-char (point-min))
      (while (and (not found) (not (eobp)))
        (when (and (org-at-heading-p)
                   (progn (end-of-line) (org-point-at-end-of-empty-headline)))
          (setq found (point)))
        (forward-line 1)))
    found))

(defun hc-case (text at keys)
  (erase-buffer)
  (insert text)
  (let ((org-startup-folded 'showeverything)) (org-mode))
  (goto-char at)
  (setq hc-said nil last-command nil)
  (condition-case err
      (execute-kbd-macro (kbd keys))
    (error (setq hc-said (format "ERROR %s" (error-message-string err)))))
  (format "%d %s %s" (1- (point))
          (if (and hc-said (not (string-empty-p hc-said)))
              (replace-regexp-in-string " " "_" (hc-escape hc-said))
            "-")
          (hc-escape (buffer-string))))

(random "oso-org-empty-heading")
(princ (format "; Made by corpus.el with Org %s in Emacs %s.\n" (org-release) emacs-version))
(switch-to-buffer (get-buffer-create "levels.org"))
(dolist (text (append '("* H\n** \n" "* H\n* \n" "** \n" "* A\n** B\n*** \n" "* A\n*** B\n** \n"
                        "* A\n** B\n**** \n" "intro\n** \n" "* H\n** TODO \n" "* H\n** :tag:\n")
                      (let (docs) (dotimes (_ 300) (push (hc-doc) docs)) (nreverse docs))))
  (let ((at (hc-empty-line-end text)))
    (when at
      (princ (format "doc %s\nat %d\n" (hc-escape text) (1- at)))
      (dolist (count '(1 2 3 4 5))
        (princ (format "tab %d %s\n" count
                       (hc-case text at (mapconcat #'identity (make-list count "TAB") " ")))))
      (let ((stars (save-excursion
                     (erase-buffer) (insert text) (goto-char at) (forward-line 0)
                     (skip-chars-forward "*") (point))))
        (dolist (count '(1 2))
          (princ (format "stars %d %s\n" count
                         (hc-case text stars
                                  (mapconcat #'identity (make-list count "TAB") " ")))))))))

;;; corpus.el ends here
